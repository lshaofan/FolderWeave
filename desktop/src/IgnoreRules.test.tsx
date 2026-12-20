// @vitest-environment jsdom
import { cleanup, fireEvent, render, screen } from '@testing-library/react'
import { afterEach, expect, test, vi } from 'vitest'
import { invoke } from '@tauri-apps/api/core'
import { IgnoreRules } from './IgnoreRules'

import fixture from '../../tests/ignore-v1.json'
import desktop from '../../tests/desktop-v1.json'

vi.mock('@tauri-apps/api/core', () => ({ invoke: vi.fn() }))
afterEach(() => { cleanup(); vi.resetAllMocks() })

const props = { session: 's1', cursor: 'a1', language: 'zh' as const, busy: false,
  onBusy: vi.fn(), onChanged: vi.fn(), onExpired: vi.fn() }

test('only reads rules after the editor opens and propagates an expired session', async () => {
  vi.mocked(invoke).mockRejectedValueOnce({ code: 'STALE_SESSION' })
  render(<IgnoreRules {...props} />)
  expect(invoke).not.toHaveBeenCalled()
  fireEvent.click(screen.getByRole('button', { name: '忽略规则' }))
  await vi.waitFor(() => expect(props.onExpired).toHaveBeenCalled())
  expect(invoke).toHaveBeenCalledWith('ignore_current', { session: 's1', cursor: 'a1' })
})


test('requires explicit permission, keeps a failed draft, and sends the v1 contract', async () => {
  const request = vi.mocked(invoke)
  request.mockResolvedValueOnce(fixture.view).mockRejectedValueOnce(fixture.conflict)
  render(<IgnoreRules {...props} />)
  fireEvent.click(screen.getByRole('button', { name: '忽略规则' }))
  fireEvent.change(await screen.findByLabelText('应用范围'), { target: { value: 'project' } })
  fireEvent.click(screen.getByRole('button', { name: '添加规则' }))
  fireEvent.change(screen.getByLabelText('匹配类型 1'), { target: { value: 'extension' } })
  fireEvent.change(screen.getByLabelText('匹配值 1'), { target: { value: 'tmp' } })
  const save = screen.getByRole('button', { name: '保存规则' })
  expect(save.hasAttribute('disabled')).toBe(true)
  fireEvent.click(screen.getByLabelText(/允许写入/))
  fireEvent.click(save)
  expect((await screen.findByRole('alert')).textContent).toMatch(/规则已变化/)
  expect(request).toHaveBeenLastCalledWith('ignore_save', { session: 's1', cursor: 'a1', edit: fixture.edit })
  expect((screen.getByLabelText('匹配值 1') as HTMLInputElement).value).toBe('tmp')
  expect(props.onChanged).not.toHaveBeenCalled()
})

test('global changes never authorize a project file', async () => {
  const request = vi.mocked(invoke)
  request.mockResolvedValueOnce(fixture.view).mockResolvedValueOnce(desktop.folder)
  render(<IgnoreRules {...props} language="en" />)
  fireEvent.click(screen.getByRole('button', { name: 'Ignore rules' }))
  fireEvent.click(await screen.findByLabelText(/Follow .gitignore/))
  fireEvent.click(screen.getByRole('button', { name: 'Save rules' }))
  await vi.waitFor(() => expect(props.onChanged).toHaveBeenCalledWith(desktop.folder))
  expect(request).toHaveBeenLastCalledWith('ignore_save', { session: 's1', cursor: 'a1',
    edit: { ...fixture.edit, scope: 'global', followGit: false, rules: [], allowFile: false } })
})

test('only changed rules or Git settings block closing, until reverted or cancelled', async () => {
  vi.mocked(invoke).mockResolvedValueOnce(fixture.view)
  const onDirty = vi.fn()
  render(<IgnoreRules {...props} onDirty={onDirty} />)
  fireEvent.click(screen.getByRole('button', { name: '忽略规则' }))
  const follow = await screen.findByLabelText('遵循 .gitignore')
  expect(onDirty).not.toHaveBeenCalledWith(true)
  fireEvent.click(follow)
  expect(onDirty).toHaveBeenLastCalledWith(true)
  fireEvent.click(follow)
  expect(onDirty).toHaveBeenLastCalledWith(false)
  fireEvent.change(screen.getByLabelText('应用范围'), { target: { value: 'project' } })
  fireEvent.click(screen.getByLabelText(/允许写入/))
  expect(onDirty).toHaveBeenLastCalledWith(false)
  fireEvent.click(screen.getByText('添加规则'))
  expect(onDirty).toHaveBeenLastCalledWith(true)
  fireEvent.click(screen.getByLabelText('移除规则 1'))
  expect(onDirty).toHaveBeenLastCalledWith(false)
  fireEvent.click(screen.getByText('添加规则'))
  fireEvent.keyDown(screen.getByLabelText('匹配值 1'), { key: 'Escape' })
  expect(onDirty).toHaveBeenLastCalledWith(false)
})

test('a read-only panel cannot request write permission and unknown versions fail closed', async () => {
  vi.mocked(invoke).mockResolvedValueOnce({ ...fixture.view, globalWritable: false, projectState: 'readOnly' })
    .mockResolvedValueOnce({ ...fixture.view, version: 2 })
  const onDirty = vi.fn()
  render(<IgnoreRules {...props} onDirty={onDirty} />)
  const open = screen.getByRole('button', { name: '忽略规则' })
  fireEvent.click(open)
  fireEvent.change(await screen.findByLabelText('应用范围'), { target: { value: 'project' } })
  expect(screen.queryByText(/允许写入/)).toBeNull()
  expect(screen.queryByText(/保存规则/)).toBeNull()
  expect(onDirty).not.toHaveBeenCalledWith(true)
  fireEvent.click(open)
  fireEvent.click(open)
  await screen.findByRole('alert')
  expect(screen.queryByText(/保存规则/)).toBeNull()
})

test.each(['STALE_REVISION', 'RULES_CHANGED'])('keeps drafts after %s until an explicit successful reload', async code => {
  const request = vi.mocked(invoke)
  request.mockResolvedValueOnce(fixture.view).mockRejectedValueOnce({ code })
    .mockRejectedValueOnce({ code: 'STORAGE_ERROR' })
    .mockResolvedValueOnce({ ...fixture.view, revision: 'next', global: [{ kind: 'name', value: 'other' }] })
    .mockResolvedValueOnce(desktop.folder)
  const onDirty = vi.fn()
  render(<IgnoreRules {...props} onDirty={onDirty} />)
  fireEvent.click(screen.getByText('忽略规则'))
  fireEvent.click(await screen.findByText('添加规则'))
  const input = screen.getByLabelText('匹配值 1') as HTMLInputElement
  fireEvent.change(input, { target: { value: 'draft' } })
  const save = screen.getByText('保存规则') as HTMLButtonElement
  fireEvent.click(save)
  expect((await screen.findByRole('alert')).textContent).toMatch(/规则已变化/)
  expect(input.value).toBe('draft')
  fireEvent.change(input, { target: { value: 'updated' } })
  expect(save.disabled).toBe(true)
  fireEvent.click(screen.getByText('重新读取'))
  await screen.findByRole('alert')
  expect(input.value).toBe('updated')
  expect(onDirty).toHaveBeenLastCalledWith(true)
  expect(save.disabled).toBe(true)
  fireEvent.click(screen.getByText('重新读取'))
  await screen.findByDisplayValue('other')
  expect(onDirty).toHaveBeenLastCalledWith(false)
  fireEvent.change(input, { target: { value: 'confirmed' } })
  fireEvent.click(save)
  await vi.waitFor(() => expect(props.onChanged).toHaveBeenCalledWith(desktop.folder))
  expect(onDirty).toHaveBeenLastCalledWith(false)
  expect(request).toHaveBeenLastCalledWith('ignore_save', { session: 's1', cursor: 'a1',
    edit: { ...fixture.edit, scope: 'global', revision: 'next', rules: [{ kind: 'name', value: 'confirmed' }], allowFile: false } })
})
