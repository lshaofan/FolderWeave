// @vitest-environment jsdom
import { useState } from 'react'
import { Folder, useFolder } from './Folder'
import { afterEach, expect, it, vi } from 'vitest'
import { act, cleanup, fireEvent, render, screen } from '@testing-library/react'
import { invoke } from '@tauri-apps/api/core'
import { Migration } from './Migration'
import preview from '../../tests/migration-v1.json'

vi.mock('@tauri-apps/api/core', () => ({ invoke: vi.fn() }))
const request = vi.mocked(invoke)
const props = { session: 's', cursor: 'c', language: 'zh' as const, busy: false,
  onExpired: vi.fn(), onBusy: vi.fn(), onChanged: vi.fn() }
afterEach(() => { cleanup(); vi.resetAllMocks() })

it('previews without writing and confirms exactly the previewed migration', async () => {
  request.mockResolvedValueOnce(preview).mockResolvedValueOnce({ storage: 'project', canSave: false,
    project: { id: preview.id, topic: preview.topic, formatVersion: 1 } })
  render(<Migration {...props} />)
  expect(request).not.toHaveBeenCalled()
  fireEvent.click(screen.getByText('存储与恢复'))
  const apply = await screen.findByText('确认迁移')
  expect(request.mock.calls).toEqual([['migration_preview', { session: 's', cursor: 'c' }]])
  fireEvent.click(apply)
  await screen.findByText('迁移完成')
  expect(request).toHaveBeenLastCalledWith('migration_apply', { session: 's', cursor: 'c', token: preview.token })
  expect(props.onChanged).toHaveBeenCalledOnce()
})

it('disables confirmation when the estimate exceeds the available destination space', async () => {
  request.mockResolvedValueOnce({ ...preview, availableBytes: 0 })
  render(<Migration {...props} />)
  fireEvent.click(screen.getByText('存储与恢复'))
  expect((await screen.findByRole('alert')).textContent).toContain('空间不足')
  const confirm = screen.getByText('确认迁移') as HTMLButtonElement
  expect(confirm.disabled).toBe(true)
  fireEvent.click(confirm)
  fireEvent.keyDown(confirm, { key: 'Escape' })
  expect(document.activeElement).toBe(screen.getByText('存储与恢复'))
  expect(request).toHaveBeenCalledOnce()
})

it('copies only the displayed Git ignore patterns and supports a manual fallback', async () => {
  const writeText = vi.fn().mockRejectedValueOnce(new Error('unavailable')).mockResolvedValueOnce(undefined)
  Object.defineProperty(navigator, 'clipboard', { value: { writeText }, configurable: true })
  request.mockResolvedValueOnce(preview)
  render(<Migration {...props} />)
  fireEvent.click(screen.getByText('存储与恢复'))
  const copy = await screen.findByText('复制 Git 忽略规则')
  fireEvent.click(copy)
  await screen.findByText('请选中规则手动复制')
  const patterns = '/.folderweave/\n/.folderweave-init-*/\n/.folderweave-recovery-*/'
  expect(document.querySelector('code')?.textContent).toBe(patterns)
  fireEvent.click(copy)
  await screen.findByText('已复制')
  expect(writeText).toHaveBeenCalledWith(patterns)
  expect(request).toHaveBeenCalledOnce()
})

it('keeps recovery explicit and discards confirmation when the host reports a changed source', async () => {
  request.mockResolvedValueOnce({ ...preview, recovery: true }).mockRejectedValueOnce({ code: 'STORAGE_CHANGED' })
    .mockResolvedValueOnce({ ...preview, recovery: true, source: 'project' })
  render(<Migration {...props} />)
  fireEvent.click(screen.getByText('存储与恢复'))
  fireEvent.click(await screen.findByText('回滚中断的迁移'))
  expect((await screen.findByRole('alert')).textContent).toContain('重新检查')
  expect(screen.queryByText('回滚中断的迁移')).toBeNull()
  fireEvent.click(screen.getByText('存储与恢复'))
  await screen.findByText('恢复建档')
  expect(props.onChanged).not.toHaveBeenCalled()
})

it('does not confirm unknown formats and handles an expired session', async () => {
  request.mockResolvedValueOnce({ ...preview, formatVersion: 2 }).mockRejectedValueOnce({ code: 'STALE_SESSION' })
  render(<Migration {...props} language="en" />)
  fireEvent.click(screen.getByText('Storage & recovery'))
  expect((await screen.findByRole('alert')).textContent).toContain('newer')
  fireEvent.click(screen.getByText('Storage & recovery'))
  await vi.waitFor(() => expect(props.onExpired).toHaveBeenCalledOnce())
  expect(props.onChanged).not.toHaveBeenCalled()
})

it('keeps the busy interval until the post-migration folder refresh finishes', async () => {
  const events: string[] = []
  request.mockResolvedValueOnce(preview).mockResolvedValueOnce({ storage: 'project', canSave: false,
    project: { id: preview.id, topic: preview.topic, formatVersion: 1 } })
  render(<Migration {...props} onBusy={busy => events.push(busy ? 'start' : 'end')} onChanged={async () => { events.push('refresh') }} />)
  fireEvent.click(screen.getByText('存储与恢复'))
  fireEvent.click(await screen.findByText('确认迁移'))
  await screen.findByText('迁移完成')
  expect(events).toEqual(['start', 'end', 'start', 'refresh', 'end'])
})

const folder = {
  tabId: 't', cursor: 'c', git: null, page: 1, hasNext: false, breadcrumbs: ['设计目录'],
  storageHint: 'private' as const, entries: [],
}
const saved = { storage: 'project', canSave: false, project: { id: preview.id, topic: preview.topic, formatVersion: 1 } }

function Directory() {
  const [busy, setBusy] = useState(false)
  const state = useFolder('s', 'zh', props.onExpired, busy, true, undefined, folder)
  return <Folder {...state} language="zh" onExpired={props.onExpired} savingProject={busy}
    onProjectSaving={value => { props.onBusy(value); setBusy(value) }} capabilities={['migration']}
    coordination={{ session: 's', refreshProject: props.onChanged }} />
}

it('shows recovery in its own directory step, preserves the result and restores focus after a cursor change', async () => {
  let release!: (value: typeof folder) => void
  const refreshed = new Promise<typeof folder>(resolve => { release = resolve })
  request.mockResolvedValueOnce({ ...preview, recovery: true, source: 'project' }).mockResolvedValueOnce(saved)
    .mockReturnValueOnce(refreshed)
  render(<Directory />)
  fireEvent.click(screen.getByText('存储与恢复'))
  const apply = await screen.findByText('恢复建档')
  expect(document.activeElement).toBe(screen.getByRole('heading', { name: '恢复确认' }))
  expect(screen.queryByRole('button', { name: '返回工作台' })).toBeNull()
  fireEvent.click(apply)
  await screen.findByText('正在重新读取目录…')
  expect(props.onBusy).toHaveBeenLastCalledWith(true)
  await act(async () => { release({ ...folder, cursor: 'new' }) })
  await screen.findByText('恢复完成')
  expect(document.activeElement).toBe(screen.getByText('存储与恢复'))
  expect(props.onBusy).toHaveBeenLastCalledWith(false)
  expect(props.onChanged).toHaveBeenCalledOnce()
  expect(request.mock.calls.map(([name]) => name)).toEqual(['migration_preview', 'migration_apply', 'folder_navigate'])
})

it('retries a failed folder refresh after successful migration without applying twice', async () => {
  request.mockResolvedValueOnce(preview).mockResolvedValueOnce(saved).mockRejectedValueOnce({ code: 'READ_FAILED' })
    .mockResolvedValueOnce({ ...folder, cursor: 'new' })
  render(<Directory />)
  fireEvent.click(screen.getByText('存储与恢复'))
  fireEvent.click(await screen.findByText('确认迁移'))
  expect((await screen.findByRole('alert')).textContent).toContain('迁移完成，目录刷新失败')
  const retry = screen.getByText('重新读取目录')
  expect(document.activeElement).toBe(retry)
  fireEvent.click(retry)
  await screen.findByText('迁移完成')
  expect(request.mock.calls.map(([name]) => name)).toEqual(['migration_preview', 'migration_apply', 'folder_navigate', 'folder_navigate'])
  expect(document.activeElement).toBe(screen.getByText('存储与恢复'))
})

it('returns to the directory with Escape, the back button and a rejected confirmation', async () => {
  request.mockResolvedValueOnce(preview).mockResolvedValueOnce(preview).mockResolvedValueOnce(preview)
    .mockRejectedValueOnce({ code: 'READ_ONLY' })
  render(<Directory />)
  fireEvent.click(screen.getByText('存储与恢复'))
  fireEvent.keyDown(await screen.findByText('确认迁移'), { key: 'Escape' })
  expect(document.activeElement).toBe(screen.getByText('存储与恢复'))
  fireEvent.click(screen.getByText('存储与恢复'))
  fireEvent.click(await screen.findByRole('button', { name: '返回目录' }))
  expect(document.activeElement).toBe(screen.getByText('存储与恢复'))
  fireEvent.click(screen.getByText('存储与恢复'))
  fireEvent.click(await screen.findByText('确认迁移'))
  expect((await screen.findByRole('alert')).textContent).toContain('只读')
  expect(document.activeElement).toBe(screen.getByText('存储与恢复'))
  expect(request.mock.calls.map(([name]) => name)).toEqual(['migration_preview', 'migration_preview', 'migration_preview', 'migration_apply'])
})
