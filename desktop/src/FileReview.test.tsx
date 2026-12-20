// @vitest-environment jsdom
import { act, cleanup, fireEvent, render, screen, within } from '@testing-library/react'
import { afterEach, expect, it, vi } from 'vitest'
import { invoke } from '@tauri-apps/api/core'
import wire from '../../tests/file-review-v1.json'
import { FileReviewPage } from './FileReviewPage'

vi.mock('@tauri-apps/api/core', () => ({ invoke: vi.fn() }))
const invokeMock = vi.mocked(invoke)
const props = { session: 's', cursor: 'c', tabId: 'tab', layoutKey: 'layout', language: 'zh' as const,
  onBack: vi.fn(), onBusy: vi.fn(), onChanged: vi.fn(), onExpired: vi.fn() }
afterEach(() => { cleanup(); vi.resetAllMocks() })

it('requires a fresh selection after a conflict and excludes a now-protected candidate', async () => {
  let view = wire.view
  invokeMock.mockImplementation(async name => {
    if (name === 'file_review') return view
    if (name === 'file_reconnect') throw wire.conflict
  })
  render(<FileReviewPage {...props}/>)
  fireEvent.click(within((await screen.findByText('原件已被替换')).closest('li')!).getByRole('button'))
  fireEvent.click(screen.getByRole('radio', { name: /合同.txt/ }))
  fireEvent.click(screen.getByRole('button', { name: '确认重连' }))
  expect((await screen.findByRole('alert')).textContent).toContain('请刷新后重新选择')
  expect(screen.queryByRole('radio')).toBeNull()

  view = { ...view, revision: 'target-now-protected', items: view.items.map(item => item.id === 'new'
    ? { ...item, canTarget: false } : item) }
  fireEvent.click(screen.getByRole('button', { name: '刷新复核' }))
  fireEvent.click(within((await screen.findByText('原件已被替换')).closest('li')!).getByRole('button'))
  expect(screen.queryByRole('radio', { name: /合同.txt/ })).toBeNull()
  expect(screen.getByRole('button', { name: '确认重连' }).matches(':disabled')).toBe(true)
  expect(invokeMock.mock.calls.filter(([name]) => name === 'file_reconnect')).toHaveLength(1)
})

it('identifies a disconnected record without a path and never offers a different file type', async () => {
  invokeMock.mockResolvedValue(wire.view)
  render(<FileReviewPage {...props}/>)
  fireEvent.click(within((await screen.findByText('记录 prior')).closest('li')!).getByRole('button'))
  expect(screen.getByRole('region', { name: '核对重连位置' }).textContent).toContain('记录 prior')
  expect(screen.getByText('当前目录没有可重连的同类记录。')).toBeTruthy()
  expect(screen.queryByRole('radio')).toBeNull()
  expect(screen.getByRole('button', { name: '确认重连' }).matches(':disabled')).toBe(true)
})

it('distinguishes two replaced records at the same path and sends the selected full record ID', async () => {
  const [old, ...items] = wire.view.items
  const first = { ...old!, id: 'abcdefgh-1aaa-4444-8888-123456789012' }
  const second = { ...old!, id: 'abcdefgh-2bbb-4444-8888-123456789012' }
  invokeMock.mockImplementation(async name =>
    name === 'file_review' ? { ...wire.view, items: [first, second, ...items] } : undefined)
  render(<FileReviewPage {...props}/>)
  const records = within(await screen.findByRole('region', { name: '文件记录' }))
  expect(records.getByText('记录 abcdefgh-1')).toBeTruthy()
  expect(records.getByText('记录 abcdefgh-2')).toBeTruthy()
  expect(records.queryByText('记录 new')).toBeNull()
  fireEvent.change(records.getByRole('searchbox'), { target: { value: second.id } })
  expect(records.queryByText('记录 abcdefgh-1')).toBeNull()
  fireEvent.click(records.getByRole('button', { name: /选择重连.*abcdefgh-2/ }))
  const confirm = within(screen.getByRole('region', { name: '核对重连位置' }))
  expect(confirm.getByText('记录 abcdefgh-2')).toBeTruthy()
  expect(confirm.queryByText('记录 abcdefgh-1')).toBeNull()
  fireEvent.click(screen.getByRole('radio', { name: /合同.txt/ }))
  fireEvent.click(confirm.getByRole('button', { name: '确认重连' }))
  expect(invokeMock).toHaveBeenCalledWith('file_reconnect', { ...wire.request, source: second.id })
})

it('pages location history in batches of 100 and labels a truncated host history', async () => {
  const history = Array.from({ length: 201 }, (_, index) => ({ from: [`原位置 ${index + 1}`],
    to: [`新位置 ${index + 1}`], kind: 'renamed' }))
  invokeMock.mockResolvedValue({ ...wire.view, history, historyLimited: true })
  render(<FileReviewPage {...props}/>)
  const location = within(await screen.findByRole('region', { name: '位置历史' }))
  expect(location.getByText('仅展示部分位置历史')).toBeTruthy()
  expect(location.getAllByRole('listitem')).toHaveLength(100)
  expect(location.getByRole('button', { name: '上一页' }).matches(':disabled')).toBe(true)
  fireEvent.click(location.getByRole('button', { name: '下一页' }))
  expect(location.getByText('原位置 101')).toBeTruthy()
  expect(location.getAllByRole('listitem')).toHaveLength(100)
  fireEvent.click(location.getByRole('button', { name: '下一页' }))
  expect(location.getByText('原位置 201')).toBeTruthy()
  expect(location.getAllByRole('listitem')).toHaveLength(1)
  expect(location.getByRole('button', { name: '下一页' }).matches(':disabled')).toBe(true)
  fireEvent.click(location.getByRole('button', { name: '上一页' }))
  expect(location.getByText('原位置 101')).toBeTruthy()
})

it('drops a comparison result that arrives after the comparison scope is withdrawn', async () => {
  let finish!: (value: unknown) => void
  const result = new Promise(resolve => { finish = resolve })
  invokeMock.mockImplementation(async name => name === 'file_review' ? wire.view : result)
  render(<FileReviewPage {...props}/>)
  fireEvent.click(await screen.findByRole('button', { name: '比较文件内容' }))
  fireEvent.click(screen.getByRole('checkbox', { name: /合同.txt/ }))
  fireEvent.click(screen.getByRole('checkbox', { name: /草稿.txt/ }))
  fireEvent.click(screen.getByRole('button', { name: '比较所选文件' }))
  act(() => { window.dispatchEvent(new CustomEvent('folderweave-change', {
    detail: { tabId: 'other-tab', layoutKey: 'layout', kind: 'project' },
  })) })
  await act(async () => finish(wire.comparison))
  expect(screen.getByRole('alert').textContent).toContain('请刷新后重新选择')
  expect(screen.queryByText('两份文件的内容相同，各自保留独立身份。')).toBeNull()
  expect(screen.queryByText('合同.txt')).toBeNull()
})
