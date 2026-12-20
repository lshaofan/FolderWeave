// @vitest-environment jsdom
import { cleanup, fireEvent, render, screen, waitFor, within } from '@testing-library/react'
import { invoke } from '@tauri-apps/api/core'
import { afterEach, expect, it, vi } from 'vitest'
import { SpaceFile } from './SpaceFile'
import type { FolderPage } from './bridge/folder'
import type { SpaceView } from './bridge/spaceFile'

vi.mock('@tauri-apps/api/core', () => ({ invoke: vi.fn() }))
const request = vi.mocked(invoke)
const contract: FolderPage = { tabId: 't1', cursor: 'f1', breadcrumbs: ['合同'], git: null,
  storageHint: 'project', entries: [], page: 0, hasNext: false }
const drawings = { ...contract, tabId: 't2', cursor: 'f2', breadcrumbs: ['图纸', '平面图'] }
const pages = [contract, drawings]
const saved: SpaceView = { id: 'doc', roots: [
  { id: 'r1', label: '合同', page: contract, linkedTo: 'r2', layout: null },
  { id: 'r2', label: '图纸', page: drawings, linkedTo: 'r1', layout: null },
] }

function props() {
  return {
    pages, language: 'zh' as const, document: null as SpaceView | null, session: 's1',
    readOnly: false, onChange: vi.fn(), onClose: vi.fn(), onExpired: vi.fn(), onBusy: vi.fn(), onDirty: vi.fn(),
  }
}

afterEach(() => { cleanup(); request.mockReset() })

it('保存所有已打开的目录和双向关联，保留当前页面', async () => {
  const state = props()
  request.mockResolvedValueOnce(saved)
  render(<SpaceFile {...state} />)
  const first = screen.getByRole('combobox', { name: '合同的关联目录' })
  expect(within(first).queryByRole('option', { name: '合同' })).toBeNull()
  fireEvent.change(first, { target: { value: 't2' } })
  fireEvent.change(screen.getByRole('combobox', { name: '图纸的关联目录' }), { target: { value: 't1' } })
  fireEvent.click(screen.getByRole('button', { name: '另存为新文件' }))
  await waitFor(() => expect(state.onChange).toHaveBeenCalledWith(saved))
  expect(request).toHaveBeenLastCalledWith('space_file_save', { session: 's1', roots: [
    { cursor: 'f1', linkedTo: 1 }, { cursor: 'f2', linkedTo: 0 },
  ] })
  expect(state.onClose).not.toHaveBeenCalled()
})

it('保留离线关联并阻止另存，逐根重连可取消或返回完整文档', async () => {
  const state = props()
  request.mockResolvedValueOnce(null).mockResolvedValueOnce(saved)
  render(<SpaceFile {...state} document={saved} pages={[{ ...contract, cursor: 'latest' }]} />)
  const relation = screen.getByRole<HTMLSelectElement>('combobox', { name: '合同的关联目录' })
  expect(relation.selectedOptions[0]?.textContent).toBe('图纸（离线）')
  expect(screen.getByRole<HTMLButtonElement>('button', { name: '另存为新文件' }).disabled).toBe(true)
  const reconnect = screen.getByRole('button', { name: '重新连接 图纸' })
  fireEvent.click(reconnect)
  await screen.findByText('已取消选择')
  expect(state.onChange).not.toHaveBeenCalled()
  fireEvent.click(reconnect)
  await waitFor(() => expect(state.onChange).toHaveBeenCalledWith(saved))
  expect(request).toHaveBeenLastCalledWith('space_file_reconnect', { session: 's1', documentId: 'doc', rootId: 'r2' })
})

it('同名文件冲突保留修改，原生选择取消也保留修改，只有明确放弃后才返回', async () => {
  const state = props()
  request.mockRejectedValueOnce({ code: 'TARGET_EXISTS' }).mockResolvedValueOnce(null)
  render(<SpaceFile {...state} />)
  const link = screen.getByRole<HTMLSelectElement>('combobox', { name: '合同的关联目录' })
  fireEvent.change(link, { target: { value: 't2' } })
  expect(state.onDirty).toHaveBeenLastCalledWith(true)
  fireEvent.click(screen.getByRole('button', { name: '另存为新文件' }))
  expect((await screen.findByRole('alert')).textContent).toContain('同名文件已存在')
  fireEvent.click(screen.getByRole('button', { name: '放弃修改并打开 .fwspace' }))
  await screen.findByText('已取消选择')
  expect(link.value).toBe('t2')
  expect(state.onChange).not.toHaveBeenCalled()
  fireEvent.click(screen.getByRole('button', { name: '放弃修改并返回' }))
  expect(state.onDirty).toHaveBeenLastCalledWith(false)
  expect(state.onClose).toHaveBeenCalledOnce()
})

it('只读时保留打开入口并显示授权失败，失效会话交还父级处理', async () => {
  const state = props()
  request.mockRejectedValueOnce({ code: 'ACCESS_DENIED' }).mockRejectedValueOnce({ code: 'STALE_SESSION' })
  render(<SpaceFile {...state} readOnly />)
  expect(screen.getByRole<HTMLButtonElement>('button', { name: '另存为新文件' }).disabled).toBe(true)
  const open = screen.getByRole('button', { name: '打开 .fwspace' })
  fireEvent.click(open)
  expect((await screen.findByRole('alert')).textContent).toContain('无法访问')
  fireEvent.click(open)
  await waitFor(() => expect(state.onExpired).toHaveBeenCalledOnce())
  expect(state.onBusy).toHaveBeenLastCalledWith(false)
})
