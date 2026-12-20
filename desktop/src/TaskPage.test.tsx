// @vitest-environment jsdom
import { act, cleanup, fireEvent, render, screen, within } from '@testing-library/react'
import { afterEach, expect, it, vi } from 'vitest'
import { invoke } from '@tauri-apps/api/core'
import { TaskPage } from './TaskPage'
import wire from '../../tests/tasks-v1.json'

vi.mock('@tauri-apps/api/core', () => ({ invoke: vi.fn() }))
const request = vi.mocked(invoke)
const props = { session: 'space-test', cursor: 'folder-test', language: 'zh' as const,
  onClose: vi.fn(), onExpired: vi.fn() }
const empty = { version: 1, revision: '0', mode: 'balanced', effectiveMode: 'balanced',
  lowBattery: false, lowDisk: false, concurrency: 2, tasks: [] }
const activeScan = { ...wire.snapshot.tasks[0]!, revision: '2', status: 'running',
  scanned: 30, remaining: 45, filesPerSecond: 12 }

afterEach(() => { cleanup(); vi.resetAllMocks(); vi.useRealTimers() })

it('opens the task center with the host’s balanced default and no scans', async () => {
  request.mockResolvedValue(empty)
  render(<TaskPage {...props}/>)
  expect(await screen.findByRole('heading', { name: '任务中心' })).toBeTruthy()
  expect(await screen.findByText('暂无扫描任务')).toBeTruthy()
  expect((screen.getByLabelText('资源模式') as HTMLSelectElement).value).toBe('balanced')
  expect(request).toHaveBeenCalledWith('tasks_list', { version: 1, session: 'space-test', cursor: 'folder-test' })
  fireEvent.click(screen.getByRole('button', { name: '返回' }))
  expect(props.onClose).toHaveBeenCalledOnce()
})

it('starts a real host scan and pauses or resumes that attempt while showing measured work', async () => {
  let view: Record<string, unknown> = empty
  request.mockImplementation(async (name, args) => {
    if (name === 'tasks_list') return view
    const { action } = args as { action?: string }
    const task = name === 'tasks_start' ? activeScan : {
      ...activeScan, status: action === 'pause' ? 'paused' : 'running',
      revision: action === 'pause' ? '3' : '4',
    }
    view = { ...empty, revision: task.revision, tasks: [task] }
    return task
  })
  render(<TaskPage {...props} language="en"/>)
  fireEvent.click(await screen.findByRole('button', { name: 'Start scan' }))
  expect(await screen.findByText('12 entries/s')).toBeTruthy()
  expect(screen.getByText('About 45 entries remaining')).toBeTruthy()
  expect(screen.getByRole('progressbar').getAttribute('aria-valuenow')).toBe('30')
  expect(request).toHaveBeenCalledWith('tasks_start', { version: 1, session: 'space-test', cursor: 'folder-test' })
  const row = within(screen.getByRole('listitem'))
  fireEvent.click(row.getByRole('button', { name: 'Pause' }))
  expect(await row.findByText('Paused')).toBeTruthy()
  fireEvent.click(row.getByRole('button', { name: 'Resume' }))
  expect(await row.findByText('Running')).toBeTruthy()
  expect(request).toHaveBeenCalledWith('tasks_control', { version: 1,
    session: 'space-test', cursor: 'folder-test', id: activeScan.id, revision: '3', action: 'resume' })
})

it('sets the requested mode from home and displays the effective mode under resource pressure', async () => {
  let view = empty
  request.mockImplementation(async (name, args) => {
    if (name === 'tasks_set_mode') view = { ...empty, revision: '1', mode: (args as { mode: string }).mode,
      effectiveMode: 'economy', lowBattery: true, lowDisk: true, concurrency: 1 }
    return view
  })
  render(<TaskPage {...props} cursor={undefined}/>)
  const mode = await screen.findByLabelText('资源模式')
  fireEvent.change(mode, { target: { value: 'performance' } })
  expect(await screen.findByText('实际模式为节能')).toBeTruthy()
  expect(screen.getByText('低电量、磁盘空间不足')).toBeTruthy()
  expect(screen.getByText('最多同时运行 1 个任务')).toBeTruthy()
  expect((mode as HTMLSelectElement).value).toBe('performance')
  expect(screen.queryByRole('button', { name: '开始扫描' })).toBeNull()
  expect(request).toHaveBeenCalledWith('tasks_set_mode', { version: 1, session: 'space-test', cursor: undefined, mode: 'performance' })
})

it('changes priority, cancels without replacing the previous catalog, and retries as a new attempt', async () => {
  let view = { ...empty, revision: '2', tasks: [activeScan] }
  request.mockImplementation(async (name, args) => {
    if (name === 'tasks_list') return view
    const { action } = args as { action: string }
    const task = action === 'retry' ? { ...activeScan, id: 'scan-2', revision: '5', priority: 'high', scanned: 0 }
      : { ...activeScan, revision: action === 'raise' ? '3' : '4', priority: 'high',
        status: action === 'raise' ? 'running' : 'cancelled' }
    view = { ...empty, revision: task.revision, tasks: [task] }
    return task
  })
  render(<TaskPage {...props}/>)
  fireEvent.click(await screen.findByRole('button', { name: '提高优先级' }))
  expect(await screen.findByText('高优先级')).toBeTruthy()
  fireEvent.click(screen.getByRole('button', { name: '取消扫描' }))
  expect(await screen.findByText('已取消')).toBeTruthy()
  expect(screen.getByText('已有目录记录保持不变')).toBeTruthy()
  fireEvent.click(screen.getByRole('button', { name: '重试' }))
  expect(await screen.findByText('已扫描 0 个条目')).toBeTruthy()
  expect(request).toHaveBeenCalledWith('tasks_control', {
    version: 1, session: 'space-test', cursor: 'folder-test', id: activeScan.id, revision: '4', action: 'retry',
  })
})

it('ignores a late scan snapshot after pause and after changing authorized folders', async () => {
  vi.useFakeTimers()
  const running = { ...empty, revision: '2', tasks: [activeScan] }
  const paused = { ...empty, revision: '4', tasks: [{ ...activeScan, revision: '3', status: 'paused' }] }
  let resolveOld = (_view: unknown) => {}
  let calls = 0
  request.mockImplementation(async (name, args) => {
    if ((args as { cursor: string }).cursor === 'other-folder') return empty
    if (name === 'tasks_control') return paused.tasks[0]
    if (++calls === 1) return running
    if (calls === 2) return new Promise(resolve => { resolveOld = resolve })
    if (calls === 3) return paused
    return running
  })
  const element = render(<TaskPage {...props}/>)
  await act(async () => {})
  await act(() => vi.advanceTimersByTimeAsync(1500))
  await act(async () => { fireEvent.click(screen.getByRole('button', { name: '暂停' })) })
  expect(screen.getByText('已暂停')).toBeTruthy()
  await act(async () => { resolveOld(running) })
  await act(() => vi.advanceTimersByTimeAsync(1500))
  expect(screen.getByText('已暂停')).toBeTruthy()
  expect(screen.queryByText('扫描中')).toBeNull()
  await act(async () => { element.rerender(<TaskPage {...props} cursor="other-folder"/>) })
  expect(screen.getByText('暂无扫描任务')).toBeTruthy()
})

it('coalesces progress hints, ignores obsolete and foreign events, and recovers a dropped hint', async () => {
  vi.useFakeTimers()
  const running = { ...wire.snapshot, revision: '11', tasks: [activeScan] }
  let view = running
  request.mockImplementation(async () => view)
  const element = render(<TaskPage {...props}/>)
  await act(async () => {})
  const hint = (sequence: string, extra = {}) => {
    window.dispatchEvent(new CustomEvent('folderweave-task-progress', {
      detail: { ...wire.progress, cursor: props.cursor, id: activeScan.id, revision: activeScan.revision, sequence, ...extra },
    }))
  }
  hint('100', { cursor: 'another-folder' })
  hint('100', { version: 2 })
  hint('10')
  await act(() => vi.advanceTimersByTimeAsync(300))
  expect(request).toHaveBeenCalledTimes(1)

  view = { ...running, revision: '14', tasks: [{ ...activeScan, scanned: 37 }] }
  hint('12')
  hint('13')
  hint('14')
  await act(() => vi.advanceTimersByTimeAsync(249))
  expect(request).toHaveBeenCalledTimes(1)
  await act(() => vi.advanceTimersByTimeAsync(1))
  expect(request).toHaveBeenCalledTimes(2)
  expect(screen.getByText('已扫描 37 个条目')).toBeTruthy()

  view = { ...running, revision: '15', tasks: [{ ...activeScan, status: 'completed', scanned: 75, remaining: 0 }] }
  await act(() => vi.advanceTimersByTimeAsync(950))
  expect(request).toHaveBeenCalledTimes(3)
  expect(screen.getByText('已完成')).toBeTruthy()
  element.unmount()
  hint('16')
  await act(() => vi.advanceTimersByTimeAsync(1500))
  expect(request).toHaveBeenCalledTimes(3)
})

it('rejects an unsupported host reply, reports a safe error, and reloads successfully', async () => {
  request.mockResolvedValueOnce({ ...empty, tasks: [{ ...activeScan, version: 2, error: '/private/secret' }] })
    .mockResolvedValue(empty)
  render(<TaskPage {...props}/>)
  expect(await screen.findByRole('alert')).toBeTruthy()
  expect(screen.queryByText('/private/secret')).toBeNull()
  expect((screen.getByRole('button', { name: '开始扫描' }) as HTMLButtonElement).disabled).toBe(true)
  fireEvent.click(screen.getByRole('button', { name: '刷新' }))
  expect(await screen.findByText('暂无扫描任务')).toBeTruthy()
})
