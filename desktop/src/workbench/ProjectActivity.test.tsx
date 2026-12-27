// @vitest-environment jsdom
import { act, cleanup, fireEvent, screen, waitFor } from '@testing-library/react'
import { afterEach, expect, it, vi } from 'vitest'
import type { ActivityEvent, ActivityInput, ReportFormat } from '../bridge/hubActivity'
import type { HubResolvedTarget, HubState } from '../bridge/hub'
import { change, click, fixture, send } from './canvasFixture'

vi.mock('@tauri-apps/api/core', () => ({ invoke: vi.fn() }))
afterEach(() => { cleanup(); send.mockReset(); vi.useRealTimers() })

const read = 'hub_activity_read'
const clockRead = 'hub_activity_today'
const preview = 'hub_activity_report_preview'
const save = 'hub_activity_report_export'
const calls = (name: string) => send.mock.calls.filter(([cmd]) => cmd === name).map(([, args]) => args)
const day = '2028-02-29'
const event: ActivityEvent = {
  id: 'e', kind: 'stage', action: 'project.stageChanged', at: 1, date: day, title: '当时的项目',
  reason: '进入评审', objectKind: 'project', objectId: 'p', revision: 1, available: true,
  attachments: [], versionId: null, relatedEventId: null,
}
function setup() {
  const fixtureData = fixture()
  const original = send.getMockImplementation()!
  let current: HubState | undefined
  let format: ReportFormat = 'markdown'
  const control = { today: day }
  const events: ActivityEvent[] = [
    event,
    { ...event, id: 'review-event', kind: 'review', action: 'review.round', objectId: 'review-2', objectKind: 'review', title: '送审时的标题' },
  ]
  send.mockImplementation(async (cmd, args) => {
    if (cmd === 'hub_state_read' || cmd === 'hub_project_touch') {
      current ??= structuredClone(await original(cmd, args)) as HubState
      return current
    }
    if (cmd === clockRead) return { today: control.today }
    if (cmd === read) {
      const { query } = args as { query: { from?: string; to?: string; kinds: string[] } }
      return { today: control.today, events: events.filter(row =>
        (!query.from || row.date >= query.from) && (!query.to || row.date <= query.to) &&
        (!query.kinds.length || query.kinds.includes(row.kind))) }
    }
    if (cmd === 'hub_activity_add' && current) {
      const { input } = args as { input: ActivityInput }
      events.unshift({ ...event, id: 'manual-event', kind: 'manual', action: 'manual.added',
        objectKind: 'manual', objectId: 'manual-event', title: input.title, reason: input.reason,
        date: input.date ?? day, relatedEventId: input.relatedEventId ?? null, attachments: input.attachments })
      current = { ...current, revision: current.revision + 1 }
      return current
    }
    if (cmd === 'hub_activity_review_read') return {
      title: '原评审摘要', submittedSnapshotId: 'submitted-version-2', round: 2, stage: 'review',
    }
    if (cmd === 'hub_target_resolve' && current) {
      const target = await original(cmd, args) as HubResolvedTarget
      return { ...target, revision: current.revision }
    }
    if (cmd === preview) {
      format = (args as { query: { format: ReportFormat } }).query.format
      return { previewId: 'report-1', lines: ['周期内共有 1 项项目动态', '阶段变更 · 当时的项目'],
        count: 1, suggestedName: '工作小结.' + (format === 'markdown' ? 'md' : format) }
    }
    if (cmd === save) return { saved: true, fileName: '工作小结.' + (format === 'markdown' ? 'md' : format) }
    return original(cmd, args)
  })
  return { ...fixtureData, control }
}
it('项目动态支持时间筛选和以宿主日期计算本周，改变参数会撤下旧导出票据', async () => {
  await setup().mount()
  click('项目动态')
  expect(await screen.findByText('当时的项目')).toBeTruthy()
  change('类型', 'stage')
  change('起始日期', '2028-02-28')
  await waitFor(() => expect(calls(read).at(-1)).toMatchObject({
    query: { projectId: 'p', spaceId: 's', expectedRevision: 1, kinds: ['stage'], from: '2028-02-28' },
  }))
  click('周期总结')
  click('预览总结')
  expect(await screen.findByText('周期内共有 1 项项目动态')).toBeTruthy()
  expect(calls(preview)[0]).toMatchObject({
    query: { projectId: 'p', from: '2028-02-28', to: '2028-03-05', format: 'markdown' },
  })
  change('输出格式', 'docx')
  expect(screen.queryByText('周期内共有 1 项项目动态')).toBeNull()
  expect(calls(save)).toHaveLength(0)
  click('预览总结')
  expect(await screen.findByText('周期内共有 1 项项目动态')).toBeTruthy()
  click('另存总结')
  expect(await screen.findByText(/已另存.*工作小结.docx/)).toBeTruthy()
  expect(screen.queryByRole('button', { name: '另存总结' })).toBeNull()
  expect(calls(save)[0]).toMatchObject({
    input: { previewId: 'report-1' }, guard: { spaceId: 's', expectedRevision: 1, operationId: expect.any(String) },
  })
})

it('补充事件关联旧记录和授权附件，跨过滤定位按原记录标识核实', async () => {
  await setup().mount()
  click('项目动态')
  await screen.findByText('当时的项目')
  change('类型', 'stage')
  await waitFor(() => expect(screen.queryByText('送审时的标题')).toBeNull())
  click('补充说明')
  change('事件标题', '现场复核')
  change('理由', '已核对尺寸')
  change('附件目录', 'f1')
  fireEvent.click(await screen.findByRole('button', { name: '合同.txt' }))
  await screen.findByRole('button', { name: '移除' })
  click('保存事件')
  await screen.findByRole('button', { name: '补充说明' })
  expect(calls('hub_activity_add')).toHaveLength(1)
  expect(calls('hub_activity_add')[0]).toMatchObject({
    input: { projectId: 'p', title: '现场复核', date: day, relatedEventId: 'e', reason: '已核对尺寸',
      attachments: [{ projectId: 'p', folderId: 'f1', stableId: 'obj-f1', catalogRevision: 'c1', kind: 'file', spaceId: 's' }] },
    guard: { spaceId: 's', expectedRevision: 1, operationId: expect.any(String) },
  })
  change('类型', 'manual')
  await screen.findByText('现场复核')
  click('查看关联记录')
  const previous = await screen.findByText('当时的项目')
  expect(document.activeElement).toBe(previous.closest('li'))
  const count = calls('hub_target_resolve').length
  click('定位附件 1')
  await waitFor(() => expect(calls('hub_target_resolve').slice(count)[0]).toMatchObject({
    query: { expectedRevision: 2, folderId: 'f1', projectId: 'p', selector: { by: 'record', stableId: 'obj-f1' } },
  }))
})

it('只读仍可核对真实评审与预览总结，禁用另存和补写', async () => {
  await setup().mount('readOnly')
  click('项目动态')
  await screen.findByText('送审时的标题')
  change('类型', 'review')
  await waitFor(() => expect(screen.queryByText('当时的项目')).toBeNull())
  click('查看对象')
  expect(await screen.findByText('原评审摘要')).toBeTruthy()
  expect(calls('hub_activity_review_read')[0]).toMatchObject({ query: { projectId: 'p', eventId: 'review-event' } })
  expect(screen.queryByRole('button', { name: '补充事件' })).toBeNull()
  click('周期总结')
  click('预览总结')
  expect(await screen.findByText('周期内共有 1 项项目动态')).toBeTruthy()
  expect(screen.getByRole<HTMLButtonElement>('button', { name: '另存总结' }).disabled).toBe(true)
  expect(calls(save)).toHaveLength(0)
})

it('跨周与月末后更新宿主周期，回焦重新核对日期并保留显式日期输入', async () => {
  const { mount, control } = setup()
  await mount()
  control.today = '2029-09-30'
  vi.useFakeTimers({ toFake: ['Date', 'setTimeout', 'clearTimeout'] })
  vi.setSystemTime(new Date(2029, 8, 30, 23, 59, 59))
  await act(async () => click('项目动态'))
  click('周期总结')
  await act(async () => click('预览总结'))
  expect(calls(preview)[0]).toMatchObject({ query: { from: '2029-09-24', to: '2029-09-30' } })
  control.today = '2029-10-01'
  await act(async () => { await vi.advanceTimersByTimeAsync(2_000) })
  expect(screen.queryByRole('button', { name: '另存总结' })).toBeNull()
  expect(screen.getByText('2029-10-01 → 2029-10-07')).toBeTruthy()
  change('统计周期', 'month')
  expect(screen.getByText('2029-10-01 → 2029-10-31')).toBeTruthy()
  click('补充事件')
  const date = screen.getByLabelText<HTMLInputElement>('事件日期')
  expect(date.value).toBe('2029-10-01')
  control.today = '2029-10-02'
  await act(async () => fireEvent(window, new Event('focus')))
  expect(date.value).toBe('2029-10-02')
  change('事件日期', '2029-09-30')
  control.today = '2029-10-03'
  await act(async () => fireEvent(window, new Event('focus')))
  expect(date.value).toBe('2029-09-30')
  expect(date.max).toBe('2029-10-03')
})

it('总结预览提示核对私人文字，切换报告类型筛选后需重新预览', async () => {
  await setup().mount()
  click('项目动态')
  await screen.findByText('当时的项目')
  click('周期总结')
  click('预览总结')
  expect(await screen.findByText(/自动筛查可能漏掉私人文字/)).toBeTruthy()
  change('类型', 'review')
  expect(screen.queryByRole('button', { name: '另存总结' })).toBeNull()
  click('预览总结')
  await waitFor(() => expect(calls(preview)[1]).toMatchObject({ query: { kinds: ['review'] } }))
})

it('导出前发现日期变化时撤回预览并拦截旧票据', async () => {
  const { mount, control } = setup()
  await mount()
  control.today = '2029-09-30'
  click('项目动态')
  await screen.findByText('当时的项目')
  click('周期总结')
  click('预览总结')
  expect(await screen.findByText('周期内共有 1 项项目动态')).toBeTruthy()
  control.today = '2029-10-01'
  click('另存总结')
  expect(await screen.findByText('本机日期已更新，请核对日期后再继续。')).toBeTruthy()
  expect(screen.getByText('2029-10-01 → 2029-10-07')).toBeTruthy()
  expect(screen.queryByRole('button', { name: '另存总结' })).toBeNull()
  expect(calls(save)).toHaveLength(0)
})
