// @vitest-environment jsdom
import { act, cleanup, fireEvent, render, screen, within } from '@testing-library/react'
import { afterEach, expect, it, vi } from 'vitest'
import { createDefaultHubState, type HubTodo } from '../bridge/hub'
import { TodosView } from './TodosView'
import { WorkbenchView } from './WorkbenchView'

const noop = () => {}
const asyncNoop = async () => {}

function workbench(state = createDefaultHubState('test-space')) {
  const save = vi.fn(async () => true)
  render(<WorkbenchView session="test-session" state={state} readOnly={false} busy={false}
    language="zh" openLibrary={noop} stale={noop} onNewProject={noop} onOpenProject={noop}
    onNavigate={noop} onQuickAddTodo={save} onToggleTodo={asyncNoop} onUpsertNote={async () => undefined}
    onDeleteNote={asyncNoop} onNoteToTodo={asyncNoop} />)
  return save
}

function todos(state = createDefaultHubState('test-space'), initialMode: 'list' | 'calendar' = 'list') {
  const save = vi.fn(async () => true)
  render(<TodosView state={state} initialMode={initialMode} readOnly={false} language="zh"
    onUpsertTodo={save} onDeleteTodo={asyncNoop} onOpenProject={noop} onExportCsv={asyncNoop} />)
  return save
}

function setDate(year: number, month: number, day: number, hour: number, minute: number, second = 0) {
  vi.setSystemTime(new Date(year, month - 1, day, hour, minute, second))
}

function todo(title: string, dueDate: string | null, completed = false): HubTodo {
  return {
    id: title, title, dueDate, completed, projectId: null, priority: 'medium', tags: [],
    kind: 'todo', progress: 0, subtasks: [], sourceNoteId: null, completedAt: null, createdAt: 0, updatedAt: 0,
  }
}

async function submit(input: HTMLElement, title: string) {
  fireEvent.change(input, { target: { value: title } })
  await act(async () => {
    fireEvent.keyDown(input, { key: 'Enter' })
  })
}

afterEach(() => {
  cleanup()
  vi.useRealTimers()
})

it('工作台在时钟跨年但界面尚未刷新时，提交今天的待办使用当前本地日期', async () => {
  vi.useFakeTimers({ toFake: ['Date', 'setTimeout', 'clearTimeout'] })
  setDate(2028, 12, 31, 23, 58)
  const save = workbench()
  setDate(2029, 1, 1, 7, 0)

  await submit(screen.getByLabelText('快速添加待办'), '跨年待办')
  expect(save).toHaveBeenCalledWith('跨年待办', null, '2029-01-01')
})

it('工作台在周日跨年午夜自动更新公历日期、今日日程摘要和截止统计', () => {
  vi.useFakeTimers({ toFake: ['Date', 'setTimeout', 'clearTimeout'] })
  setDate(2028, 12, 31, 23, 59, 59)
  const state = createDefaultHubState('test-space')
  state.todos = [todo('周日截止', '2028-12-31'), todo('周一截止', '2029-01-01')]
  workbench(state)

  expect(screen.getByText('2028年12月31日 周日')).toBeTruthy()
  expect(screen.getByText('今天 1 · 逾期 0 · 本周完成 0')).toBeTruthy()
  expect(screen.getByText(/^12\/31 · 今日 1 项日程/)).toBeTruthy()
  expect(screen.queryByText(/农历/)).toBeNull()
  act(() => vi.advanceTimersByTime(1000))

  expect(screen.getByText('2029年01月01日 周一')).toBeTruthy()
  expect(screen.getByText('今天 1 · 逾期 1 · 本周完成 0')).toBeTruthy()
  expect(screen.getByText(/^1\/1 · 今日 1 项日程/)).toBeTruthy()
  expect(screen.queryByText(/农历/)).toBeNull()
})

it('工作台近期日程仅展示今天及未来 7 天节点，且今天事项不重复出现', () => {
  vi.useFakeTimers({ toFake: ['Date', 'setTimeout', 'clearTimeout'] })
  setDate(2028, 12, 1, 10, 0, 0)
  const state = createDefaultHubState('test-space')
  state.todos = [
    todo('今天事项', '2028-12-01'),
    todo('第7天事项', '2028-12-08'),
    todo('第8天事项', '2028-12-09'),
  ]
  workbench(state)

  expect(screen.getAllByText('今天事项').filter(el => el.classList.contains('hub-upcoming-title'))).toHaveLength(1)
  expect(screen.getByText('第7天事项')).toBeTruthy()
  expect(screen.queryByText('第8天事项')).toBeNull()
})

it('待办在跨月底回焦后重新分组，列表和周月历显示同一个今天', async () => {
  vi.useFakeTimers({ toFake: ['Date', 'setTimeout', 'clearTimeout'] })
  setDate(2028, 2, 29, 23, 58)
  const state = createDefaultHubState('test-space')
  state.todos = [
    todo('月底待办', '2028-02-29'),
    todo('月初待办', '2028-03-01'),
    todo('未填写日期', null),
    todo('月底已完成', '2028-02-29', true),
  ]
  const save = todos(state)
  const group = (name: string) => within(screen.getByRole('heading', { name }).closest('section')!)
  const mode = (name: string) => fireEvent.click(screen.getByRole('tab', { name }))

  expect(group('今天').getByText('月底待办')).toBeTruthy()
  setDate(2028, 3, 1, 7, 0)
  fireEvent.focus(window)
  expect(group('已逾期').getByText('月底待办')).toBeTruthy()
  expect(group('今天').getByText('月初待办')).toBeTruthy()
  expect(group('未设日期').getByText('未填写日期')).toBeTruthy()
  fireEvent.click(screen.getByRole('heading', { name: '已完成' }))
  expect(group('已完成').getByText('月底已完成')).toBeTruthy()

  mode('日历')
  expect(screen.getByPlaceholderText('+ 添加待办到 3月1日')).toBeTruthy()
  fireEvent.click(screen.getByRole('button', { name: '今天' }))
  fireEvent.click(screen.getByRole('button', { name: '月' }))
  expect(screen.getByText('2028年3月')).toBeTruthy()
  fireEvent.click(screen.getByRole('button', { name: '周' }))
  expect(screen.getByText('2028年2月28日 – 3月5日')).toBeTruthy()
  mode('列表')
  expect(group('已逾期').getByText('月底待办')).toBeTruthy()
  expect(save).not.toHaveBeenCalled()
})

it('待办周历可用方向键聚焦空白日期，选中的日期在休眠跨夜后仍用于保存', async () => {
  vi.useFakeTimers({ toFake: ['Date', 'setTimeout', 'clearTimeout'] })
  setDate(2028, 12, 28, 23, 58)
  const save = todos(undefined, 'calendar')
  const thursday = screen.getByRole('button', { name: /^2028年12月28日/ })
  const friday = screen.getByRole('button', { name: /^2028年12月29日/ })
  expect(thursday.tabIndex).toBe(0)
  expect(friday.tabIndex).toBe(-1)
  thursday.focus()
  fireEvent.keyDown(thursday, { key: 'ArrowRight' })
  expect(document.activeElement).toBe(friday)
  expect(friday.getAttribute('aria-pressed')).toBe('false')
  // jsdom 不会从原生按钮的 Enter 产生 click。detail 为 0 模拟键盘激活。
  fireEvent.click(friday, { detail: 0 })
  expect(friday.getAttribute('aria-pressed')).toBe('true')

  setDate(2028, 12, 30, 7, 0)
  act(() => vi.advanceTimersByTime(60_000))
  expect(screen.getByRole('button', { name: /^2028年12月30日/, current: 'date' })).toBeTruthy()
  await submit(screen.getByPlaceholderText('+ 添加待办到 12月29日'), '指定日期')
  expect(save).toHaveBeenCalledWith(expect.objectContaining({ title: '指定日期', dueDate: '2028-12-29' }))
})

it('日历选择今天后跨午夜直接提交会重新读表，列表保留无期限及显式日期', async () => {
  vi.useFakeTimers({ toFake: ['Date', 'setTimeout', 'clearTimeout'] })
  setDate(2028, 12, 31, 23, 58)
  const save = todos(undefined, 'calendar')
  fireEvent.click(screen.getByRole('button', { name: '今天' }))
  setDate(2029, 1, 1, 7, 0)
  await submit(screen.getByPlaceholderText('+ 添加待办到 12月31日'), '今天')
  expect(save).toHaveBeenLastCalledWith(expect.objectContaining({ title: '今天', dueDate: '2029-01-01' }))
  expect(screen.getByPlaceholderText('+ 添加待办到 1月1日')).toBeTruthy()

  fireEvent.click(screen.getByRole('tab', { name: '列表' }))
  const input = screen.getByPlaceholderText(/添加待办/)
  await submit(input, '无期限')
  expect(save).toHaveBeenLastCalledWith(expect.objectContaining({ title: '无期限', dueDate: null }))
  fireEvent.change(screen.getByLabelText('截止日期'), { target: { value: '2028-12-30' } })
  await submit(input, '指定的截止日期')
  expect(save).toHaveBeenLastCalledWith(expect.objectContaining({ title: '指定的截止日期', dueDate: '2028-12-30' }))
})
