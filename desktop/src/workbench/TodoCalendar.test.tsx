// @vitest-environment jsdom
import { act, cleanup, fireEvent, render, screen, waitFor, within } from '@testing-library/react'
import { afterEach, expect, it, vi } from 'vitest'
import { invoke } from '@tauri-apps/api/core'
import { createDefaultHubState, type HubTodo } from '../bridge/hub'
import type { CalendarView, LocalCalendarEvent } from '../bridge/hubCalendar'
import { TodoCalendarNotificationSetting, TodoCalendarReminders } from './TodoCalendarReminders'
import { TodosView } from './TodosView'

vi.mock('@tauri-apps/api/core', () => ({ invoke: vi.fn() }))
const host = vi.mocked(invoke)
const noop = () => {}
const asyncNoop = async () => {}

function item(id: string, title: string, kind: HubTodo['kind'], startDate: string, dueDate: string): HubTodo {
  return {
    id, title, kind, startDate, dueDate, completed: false, projectId: null, priority: 'medium',
    tags: [], progress: 0, subtasks: [], sourceNoteId: null, completedAt: null, createdAt: 0, updatedAt: 0,
  }
}

afterEach(() => {
  cleanup()
  host.mockReset()
  vi.unstubAllGlobals()
  localStorage.clear()
  vi.useRealTimers()
})

it('系统通知默认关闭，权限获准后在前台发出，卸载后不再读取提醒', async () => {
  vi.useFakeTimers({ toFake: ['setTimeout', 'clearTimeout', 'setInterval', 'clearInterval'] })
  const system = Object.assign(vi.fn(function () {}), {
    permission: 'granted', requestPermission: vi.fn(async () => 'granted'),
  })
  vi.stubGlobal('Notification', system)
  host.mockImplementation(async (_command, args) => ({
    missed: (args as { missed: boolean }).missed,
    items: [{ deliveryKey: 'fixture@start#-15m', title: '日程提醒测试', fireAtMs: 1000 }],
  }))
  const app = render(<><TodoCalendarNotificationSetting spaceId="local-fixture" language="zh" />
    <TodoCalendarReminders spaceId="local-fixture" session="local-session" enabled language="zh" /></>)
  await act(async () => { vi.advanceTimersByTime(3000) })
  expect(screen.getByText('错过的日历提醒')).toBeTruthy()
  expect(system).not.toHaveBeenCalled()
  await act(async () => fireEvent.click(screen.getByRole('button', { name: '系统通知' })))
  expect(screen.getByRole('button', { name: '系统通知' }).getAttribute('aria-pressed')).toBe('true')
  await act(async () => { vi.advanceTimersByTime(27_000) })
  expect(system).toHaveBeenCalledTimes(1)
  app.unmount()
  await act(async () => { vi.advanceTimersByTime(60_000) })
  expect(host).toHaveBeenCalledTimes(2)
})

const at = (hour: number) => new Date(2028, 1, 29, hour, 15).getTime()
const meeting: LocalCalendarEvent = {
  id: 'time-one', title: '时段计划', allDay: false, startMs: at(9), endMs: at(10),
  completed: false, recurrence: { frequency: 'none' }, remindBeforeMinutes: [],
}

function calendarView(event: LocalCalendarEvent = meeting): CalendarView {
  return { spaceId: 'local-fixture', revision: 3, reviews: [], entries: [{ event, occurrences: [{
    eventId: event.id, occurrenceKey: event.id + '@start', occurrenceStartMs: event.startMs, occurrenceEndMs: event.endMs,
  }] }] }
}

function renderCalendar(view = calendarView(), state = createDefaultHubState('local-fixture')) {
  vi.useFakeTimers({ toFake: ['Date'] })
  vi.setSystemTime(new Date(2028, 1, 29, 14))
  const review = vi.fn()
  host.mockImplementation(async command => {
    if (command === 'work_calendar_read') return view
    if (command === 'work_calendar_save') return 4
    throw { code: 'UNEXPECTED_COMMAND' }
  })
  render(<TodosView session="local-session" state={state} initialMode="calendar" readOnly={false} language="zh"
    onOpenProject={noop} onOpenReview={review} onUpsertTodo={async () => true} onDeleteTodo={asyncNoop} onExportCsv={asyncNoop} />)
  return review
}

it('拖动时段只产生可取消的改期草稿，提交时保留时长并带原修订', async () => {
  renderCalendar()
  fireEvent.click(screen.getByRole('button', { name: '日' }))
  const timed = () => screen.findByRole('button', { name: /时段计划/ })
  const drop = async () => {
    const dataTransfer = { setData: vi.fn(), effectAllowed: '', dropEffect: '' }
    fireEvent.dragStart(await timed(), { dataTransfer })
    fireEvent.drop(screen.getByLabelText('11:00'), { dataTransfer })
  }
  await drop()
  expect(screen.getByRole('region', { name: '日程编辑' })).toBeTruthy()
  fireEvent.click(screen.getByRole('button', { name: '取消' }))
  expect(host.mock.calls.some(([command]) => command === 'work_calendar_save')).toBe(false)
  await drop()
  fireEvent.click(screen.getByRole('button', { name: '保存日程' }))
  await waitFor(() => expect(host).toHaveBeenCalledWith('work_calendar_save', expect.objectContaining({
    scope: { spaceId: 'local-fixture', revision: 3 },
    event: expect.objectContaining({ startMs: at(11), endMs: at(12), id: meeting.id }),
  })))
})

it('保存重复时段与提前提醒，默认新日程没有提醒', async () => {
  renderCalendar()
  fireEvent.click(await screen.findByRole('button', { name: /时段计划/ }))
  const reminder = screen.getByLabelText<HTMLInputElement>('提前提醒（分钟，逗号分隔）')
  expect(reminder.value).toBe('')
  fireEvent.change(screen.getByLabelText('重复'), { target: { value: 'weekly' } })
  fireEvent.change(screen.getByLabelText('重复次数'), { target: { value: '3' } })
  fireEvent.change(reminder, { target: { value: '15, 60' } })
  fireEvent.click(screen.getByRole('button', { name: '保存日程' }))
  await waitFor(() => expect(host).toHaveBeenCalledWith('work_calendar_save', expect.objectContaining({
    event: expect.objectContaining({
      recurrence: { frequency: 'weekly', interval: 1, count: 3 },
      remindBeforeMinutes: [15, 60],
    }),
  })))
})

it('仅真实评审记录按场次 ID 定位，带审查字样的待办继续走待办入口', async () => {
  const state = createDefaultHubState('local-fixture')
  state.projects = [{
    id: 'p1', name: '合成项目', notes: '', department: '', code: '', projectType: '日常工作',
    stageId: 'stage-plan', progress: 0, manualProgress: false, startDate: null, dueDate: null,
    members: [], folders: [], inboxItems: [], pinned: false, lastOpenedAt: 0, updatedAt: 0, createdAt: 0,
  }]
  state.todos = [item('todo-only', '审查参考文件', 'todo', '2028-02-29', '2028-02-29')]
  const view = calendarView()
  view.reviews = [{ id: 'review-session-id', projectId: 'p1', title: '真实场次', scheduledAtMs: Date.parse('2028-02-29') }]
  const openReview = renderCalendar(view, state)
  fireEvent.click(screen.getByRole('button', { name: '日' }))
  const normal = screen.getByRole('button', { name: '审查参考文件' })
  expect(normal.getAttribute('data-todo-open')).toBe('todo-only')
  fireEvent.click(normal)
  expect(openReview).not.toHaveBeenCalled()
  fireEvent.click(await screen.findByRole('button', { name: '真实场次' }))
  expect(openReview).toHaveBeenCalledWith('p1', 'review-session-id')
})

it('导入 ICS 先读候选文件，确认前不写入，并从同入口导出本地日历', async () => {
  renderCalendar()
  const ics = 'BEGIN:VCALENDAR\r\nBEGIN:VEVENT\r\nUID:time-one\r\nEND:VEVENT\r\nEND:VCALENDAR'
  host.mockImplementation(async command => {
    if (command === 'work_calendar_read') return calendarView()
    if (command === 'work_calendar_import_preview') return { revision: 3, events: [meeting], duplicates: 0 }
    if (command === 'work_calendar_import_apply') return 4
    if (command === 'work_calendar_export') return { fileName: 'Fixture.ics' }
    throw { code: 'UNEXPECTED_COMMAND' }
  })
  fireEvent.click(screen.getByRole('button', { name: '导入 ICS' }))
  fireEvent.change(screen.getByLabelText('选择 ICS 文件'), { target: { files: [new File([ics], 'Fixture.ics')] } })
  expect(await screen.findByText(/Fixture\.ics · 新增 1/)).toBeTruthy()
  expect(host.mock.calls.some(([command]) => command === 'work_calendar_import_apply')).toBe(false)
  fireEvent.click(screen.getByRole('button', { name: '确认导入' }))
  expect(await screen.findByText('已导入 1 项日程')).toBeTruthy()
  expect(host).toHaveBeenCalledWith('work_calendar_import_apply', {
    version: 1, session: 'local-session', scope: { spaceId: 'local-fixture', revision: 3 }, text: ics,
  })
  const exportButton = await screen.findByRole<HTMLButtonElement>('button', { name: '导出 ICS' })
  await waitFor(() => expect(exportButton.disabled).toBe(false))
  const consent = vi.spyOn(window, 'confirm').mockReturnValueOnce(false).mockReturnValueOnce(true)
  fireEvent.click(exportButton)
  expect(host.mock.calls.some(([cmd])=>cmd==='work_calendar_export')).toBe(false)
  fireEvent.click(exportButton)
  consent.mockRestore()
  expect(await screen.findByText('已导出 Fixture.ics')).toBeTruthy()
})

it('日历日视图同时列出普通待办和任务的开始及截止日', () => {
  vi.useFakeTimers({ toFake: ['Date', 'setTimeout', 'clearTimeout'] })
  vi.setSystemTime(new Date(2028, 1, 29, 14))
  const state = createDefaultHubState('local-fixture')
  state.todos = [
    item('one', '审查材料清单', 'todo', '2028-02-29', '2028-03-01'),
    item('two', '提交蓝图', 'task', '2028-02-29', '2028-03-01'),
  ]
  render(<TodosView state={state} initialMode="calendar" readOnly={false} language="zh"
    onOpenProject={noop} onUpsertTodo={async () => true} onDeleteTodo={asyncNoop} onExportCsv={asyncNoop} />)
  fireEvent.click(screen.getByRole('button', { name: '日' }))
  const day = () => within(screen.getByRole('region', { name: '日视图' }))
  expect(day().getByRole('button', { name: '开始 · 审查材料清单' })).toBeTruthy()
  expect(day().getByRole('button', { name: '开始 · 提交蓝图' })).toBeTruthy()
  fireEvent.click(screen.getByRole('button', { name: '下一日' }))
  expect(day().getByRole('button', { name: '审查材料清单' })).toBeTruthy()
  expect(day().getByRole('button', { name: '提交蓝图' })).toBeTruthy()
})
