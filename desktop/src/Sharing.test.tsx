// @vitest-environment jsdom
import { act, cleanup, fireEvent, render, screen } from '@testing-library/react'
import { afterEach, expect, it, vi } from 'vitest'
import { invoke } from '@tauri-apps/api/core'
import fixture from '../../tests/sharing-v1.json'
import { Sharing } from './Sharing'
import { canWrite } from './bridge/sharing'
import { saveProject } from './bridge/project'

vi.mock('@tauri-apps/api/core', () => ({ invoke: vi.fn() }))
const request = vi.mocked(invoke)
const props = { session: 'space', cursor: 'root', language: 'zh' as const }
afterEach(() => { cleanup(); request.mockReset() })

it('keeps an unverified medium read-only without attempting to acquire', async () => {
  request.mockResolvedValueOnce(fixture.unverified)
  const changed = vi.fn()
  render(<Sharing {...props} onChange={changed} />)
  await screen.findByText(/未验证/)
  expect(screen.queryByRole('textbox')).toBeNull()
  expect(request.mock.calls).toEqual([['sharing_status', { session: 'space', cursor: 'root' }]])
  expect(canWrite(changed.mock.lastCall![0])).toBe(false)
})

it('shows the holder, acquires after a refresh, saves with the generation and releases', async () => {
  request.mockResolvedValueOnce(fixture.busy).mockResolvedValueOnce(fixture.available)
    .mockResolvedValueOnce(fixture.editing)
    .mockResolvedValueOnce({ storage: 'project', canSave: false, project: { id: 'a', formatVersion: 1, topic: '样本' } })
    .mockResolvedValueOnce(fixture.available)
  const changed = vi.fn()
  render(<Sharing {...props} onChange={changed} />)
  await screen.findByText('小织')
  expect(screen.queryByRole('textbox')).toBeNull()
  expect(canWrite(changed.mock.lastCall![0])).toBe(false)
  fireEvent.click(screen.getByText('重新检查'))
  const editor = await screen.findByLabelText('编辑者')
  expect((screen.getByText('申请编辑') as HTMLButtonElement).disabled).toBe(true)
  fireEvent.change(editor, { target: { value: ' 小织 ' } })
  fireEvent.click(screen.getByText('申请编辑'))
  await screen.findByText('结束编辑')
  expect(request).toHaveBeenLastCalledWith('sharing_acquire', { session: 'space', cursor: 'root', editor: '小织' })
  expect(canWrite(changed.mock.lastCall![0])).toBe(true)
  const generation = changed.mock.lastCall![0].generation
  await saveProject('space', 'root', '样本', 'project', false, generation)
  expect(request).toHaveBeenLastCalledWith('project_save', { session: 'space', cursor: 'root', topic: '样本', storage: 'project', generation })
  fireEvent.click(screen.getByText('结束编辑'))
  await screen.findByLabelText('编辑者')
  expect(request).toHaveBeenLastCalledWith('sharing_release', { session: 'space', cursor: 'root', generation })
  expect(canWrite(changed.mock.lastCall![0])).toBe(false)
})

it('ignores results from a previous root and never accepts an invalid ownership response', async () => {
  let resolve!: (view: unknown) => void
  request.mockImplementationOnce(() => new Promise(r => { resolve = r }))
    .mockResolvedValueOnce({ ...fixture.editing, generation: null })
    .mockResolvedValueOnce(fixture.available)
  const changed = vi.fn()
  const { rerender } = render(<Sharing {...props} onChange={changed} />)
  expect(screen.getByRole('status').textContent).toContain('正在核对')
  rerender(<Sharing {...props} readOnly language="en" cursor="new" onChange={changed} />)
  await screen.findByRole('alert')
  await act(async () => { resolve(fixture.editing) })
  expect(changed.mock.lastCall![0]).toBeNull()
  fireEvent.click(screen.getByText('Check again'))
  await screen.findByText(/Read only/)
  expect(screen.queryByRole('textbox')).toBeNull()
})
