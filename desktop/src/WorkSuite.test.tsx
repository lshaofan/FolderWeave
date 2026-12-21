// @vitest-environment jsdom
import { useState } from 'react'
import { cleanup, fireEvent, render, screen, waitFor, within } from '@testing-library/react'
import { afterEach, describe, expect, it, vi } from 'vitest'
import { invoke } from '@tauri-apps/api/core'
import fixture from '../../tests/templates-work-v1.json'
import {
  exportCanvasOffline,
  extractTemplatePackage,
  readCalendarSettings,
  readProgressSummary,
  readReviewSession,
  readWorkItems,
  saveCalendarSettings,
  transitionReviewComment,
  upgradeTodoToTask,
  type CalendarSettings,
  type CanvasExportResult,
  type ProgressSummary,
  type ReviewCommentStatus,
  type ReviewSession,
  type TemplatePackage,
  type WorkItem,
} from './bridge/work'
import { WorkSuitePage } from './WorkSuitePage'
import type { WorkLanguage } from './WorkCopy'

vi.mock('@tauri-apps/api/core', () => ({ invoke: vi.fn() }))
const host = vi.mocked(invoke)

const initialTodoItem: WorkItem = {
  version: 1,
  id: fixture.workItem.id,
  title: fixture.workItem.title,
  kind: 'todo',
  completed: false,
  progress: 0,
  priority: 'medium',
  dueDate: null,
  dependencies: [],
  subtasks: [],
}

function mockWorkHost(overrides?: {
  canvasExport?: CanvasExportResult
  templatePackage?: TemplatePackage
  workItems?: WorkItem[]
  upgradedItem?: WorkItem
  progressSummary?: ProgressSummary
  calendarSettings?: CalendarSettings
  reviewSession?: ReviewSession
}) {
  const canvasExport = overrides?.canvasExport ?? (fixture.canvasExport as CanvasExportResult)
  const templatePackage = overrides?.templatePackage ?? (fixture.templatePackage as TemplatePackage)
  const workItems = overrides?.workItems ?? [fixture.workItem as WorkItem]
  const upgradedItem = overrides?.upgradedItem ?? (fixture.workItem as WorkItem)
  const progressSummary = overrides?.progressSummary ?? (fixture.progressSummary as ProgressSummary)
  let calendarSettings =
    overrides?.calendarSettings ?? (fixture.calendarSettings as CalendarSettings)
  let reviewSession = overrides?.reviewSession ?? (fixture.reviewSession as ReviewSession)

  host.mockImplementation(async (command, args) => {
    if (command === 'work_canvas_export_offline') return canvasExport
    if (command === 'work_template_extract') return templatePackage
    if (command === 'work_items_list') return { version: 1, items: workItems }
    if (command === 'work_todo_upgrade') return upgradedItem
    if (command === 'work_progress_summary') {
      const { mode } = args as { mode?: string }
      if (mode && mode !== progressSummary.mode) {
        return {
          ...progressSummary,
          mode,
          basis: mode === 'taskCompletion' ? '按已完成任务自动汇总' : progressSummary.basis,
        }
      }
      return progressSummary
    }
    if (command === 'work_calendar_settings_read') return calendarSettings
    if (command === 'work_calendar_settings_save') {
      const { settings } = args as { settings: CalendarSettings }
      calendarSettings = settings
      return settings
    }
    if (command === 'work_review_session_read') return reviewSession
    if (command === 'work_review_comment_transition') {
      const { commentId, status } = args as { commentId: string; status: ReviewCommentStatus }
      reviewSession = {
        ...reviewSession,
        comments: reviewSession.comments.map((comment) =>
          comment.id === commentId ? { ...comment, status } : comment,
        ),
      }
      return reviewSession
    }
    throw new Error(`unexpected command ${String(command)}`)
  })
}

afterEach(() => {
  cleanup()
  vi.resetAllMocks()
})

describe('work bridge contracts (v1)', () => {
  it('aligns all 9 bridge commands with tests/templates-work-v1.json', async () => {
    mockWorkHost()

    const exported = await exportCanvasOffline('sess-1', 'cur-1', {
      format: 'html',
      mode: 'presentation',
      outputName: '评审画布.html',
    })
    expect(exported).toEqual(fixture.canvasExport)
    expect(host).toHaveBeenCalledWith('work_canvas_export_offline', {
      version: 1,
      session: 'sess-1',
      cursor: 'cur-1',
      options: expect.objectContaining({
        version: 1,
        format: 'html',
        mode: 'presentation',
        excludePrivate: true,
        excludeInternal: true,
        stripPaths: true,
        outputName: '评审画布.html',
      }),
    })

    const template = await extractTemplatePackage('sess-1', 'cur-1', {
      kind: 'project',
      name: '建筑方案标准模板',
    })
    expect(template).toEqual(fixture.templatePackage)
    expect(host).toHaveBeenCalledWith('work_template_extract', {
      version: 1,
      session: 'sess-1',
      cursor: 'cur-1',
      request: {
        version: 1,
        kind: 'project',
        name: '建筑方案标准模板',
        stripRealFiles: true,
        stripSensitiveFields: true,
      },
    })

    const listed = await readWorkItems('sess-1', 'cur-1')
    expect(listed).toEqual({ version: 1, items: [fixture.workItem] })
    expect(host).toHaveBeenCalledWith('work_items_list', {
      version: 1,
      session: 'sess-1',
      cursor: 'cur-1',
    })

    const upgraded = await upgradeTodoToTask('sess-1', 'cur-1', fixture.workItem.id)
    expect(upgraded).toEqual(fixture.workItem)
    expect(host).toHaveBeenCalledWith('work_todo_upgrade', {
      version: 1,
      session: 'sess-1',
      cursor: 'cur-1',
      itemId: fixture.workItem.id,
    })

    const progress = await readProgressSummary('sess-1', 'cur-1')
    expect(progress).toEqual(fixture.progressSummary)
    expect(host).toHaveBeenCalledWith('work_progress_summary', {
      version: 1,
      session: 'sess-1',
      cursor: 'cur-1',
    })

    const calendar = await readCalendarSettings('sess-1')
    expect(calendar).toEqual(fixture.calendarSettings)
    expect(host).toHaveBeenCalledWith('work_calendar_settings_read', {
      version: 1,
      session: 'sess-1',
    })

    const savedCalendar = await saveCalendarSettings(
      'sess-1',
      fixture.calendarSettings as CalendarSettings,
    )
    expect(savedCalendar).toEqual(fixture.calendarSettings)
    expect(host).toHaveBeenCalledWith('work_calendar_settings_save', {
      session: 'sess-1',
      settings: fixture.calendarSettings,
    })

    const review = await readReviewSession('sess-1', 'cur-1', fixture.reviewSession.id)
    expect(review).toEqual(fixture.reviewSession)
    expect(host).toHaveBeenCalledWith('work_review_session_read', {
      version: 1,
      session: 'sess-1',
      cursor: 'cur-1',
      reviewId: fixture.reviewSession.id,
    })

    const transitioned = await transitionReviewComment(
      'sess-1',
      'cur-1',
      fixture.reviewSession.id,
      fixture.reviewSession.comments[0]!.id,
      'resolved',
    )
    expect(transitioned.version).toBe(1)
    expect(transitioned.comments[0]?.status).toBe('resolved')
    expect(host).toHaveBeenCalledWith('work_review_comment_transition', {
      version: 1,
      session: 'sess-1',
      cursor: 'cur-1',
      reviewId: fixture.reviewSession.id,
      commentId: fixture.reviewSession.comments[0]!.id,
      status: 'resolved',
    })
  })

  it('rejects version: 2 responses and inputs with UNSUPPORTED_VERSION across all 9 commands', async () => {
    host.mockResolvedValue({ version: 2 })

    await expect(exportCanvasOffline('sess-1', 'cur-1')).rejects.toEqual({
      code: 'UNSUPPORTED_VERSION',
    })
    await expect(
      extractTemplatePackage('sess-1', 'cur-1', { name: '模板' }),
    ).rejects.toEqual({ code: 'UNSUPPORTED_VERSION' })
    await expect(readWorkItems('sess-1', 'cur-1')).rejects.toEqual({
      code: 'UNSUPPORTED_VERSION',
    })
    await expect(upgradeTodoToTask('sess-1', 'cur-1', 'item-1')).rejects.toEqual({
      code: 'UNSUPPORTED_VERSION',
    })
    await expect(readProgressSummary('sess-1', 'cur-1')).rejects.toEqual({
      code: 'UNSUPPORTED_VERSION',
    })
    await expect(readCalendarSettings('sess-1')).rejects.toEqual({
      code: 'UNSUPPORTED_VERSION',
    })
    await expect(
      saveCalendarSettings('sess-1', fixture.calendarSettings as CalendarSettings),
    ).rejects.toEqual({ code: 'UNSUPPORTED_VERSION' })
    await expect(readReviewSession('sess-1', 'cur-1')).rejects.toEqual({
      code: 'UNSUPPORTED_VERSION',
    })
    await expect(
      transitionReviewComment('sess-1', 'cur-1', 'rev-1', 'com-1', 'resolved'),
    ).rejects.toEqual({ code: 'UNSUPPORTED_VERSION' })

    // Also rejects work item list when an inner item has version: 2
    host.mockResolvedValueOnce({
      version: 1,
      items: [{ ...fixture.workItem, version: 2 }],
    })
    await expect(readWorkItems('sess-1', 'cur-1')).rejects.toEqual({
      code: 'UNSUPPORTED_VERSION',
    })

    // Also rejects unsupported input versions before calling host
    host.mockClear()
    await expect(exportCanvasOffline('sess-1', 'cur-1', { version: 2 })).rejects.toEqual({
      code: 'UNSUPPORTED_VERSION',
    })
    await expect(
      extractTemplatePackage('sess-1', 'cur-1', { version: 2, name: '模板' }),
    ).rejects.toEqual({ code: 'UNSUPPORTED_VERSION' })
    await expect(
      upgradeTodoToTask('sess-1', 'cur-1', 'item-1', { version: 2 }),
    ).rejects.toEqual({ code: 'UNSUPPORTED_VERSION' })
    await expect(
      saveCalendarSettings('sess-1', {
        ...(fixture.calendarSettings as CalendarSettings),
        version: 2,
      }),
    ).rejects.toEqual({ code: 'UNSUPPORTED_VERSION' })
    expect(host).not.toHaveBeenCalled()
  })

  it('validates unsafe or empty parameters before invoking host', async () => {
    await expect(
      exportCanvasOffline('sess-1', 'cur-1', { outputName: '../escape.html' }),
    ).rejects.toEqual({ code: 'INVALID_OUTPUT_NAME' })
    await expect(
      extractTemplatePackage('sess-1', 'cur-1', { name: '   ' }),
    ).rejects.toEqual({ code: 'INVALID_TEMPLATE_NAME' })
    await expect(upgradeTodoToTask('sess-1', 'cur-1', '')).rejects.toEqual({
      code: 'INVALID_WORK_ITEM_ID',
    })
    await expect(
      transitionReviewComment('sess-1', 'cur-1', '', 'com-1', 'resolved'),
    ).rejects.toEqual({ code: 'INVALID_REVIEW_ID' })
    await expect(
      transitionReviewComment('sess-1', 'cur-1', 'rev-1', '   ', 'resolved'),
    ).rejects.toEqual({ code: 'INVALID_COMMENT_ID' })
    expect(host).not.toHaveBeenCalled()
  })
})

describe('WorkSuitePage UI (E01-E07 & F01-F07)', () => {
  it('renders Presentation & Templates without modals, showing private/internal exclusions, path stripping, and template sanitization', async () => {
    mockWorkHost()
    const { container } = render(
      <WorkSuitePage session="sess-1" cursor="cur-1" language="zh" />,
    )

    expect(container.querySelector('dialog')).toBeNull()
    expect(screen.queryByRole('dialog')).toBeNull()

    // Execute offline canvas export
    fireEvent.click(screen.getByRole('button', { name: '执行离线导出' }))
    await waitFor(() => {
      expect(screen.getByText('已排除私密项 1 条')).toBeTruthy()
    })
    expect(screen.getByText('已排除内部项 1 条')).toBeTruthy()
    expect(screen.getByText('路径已脱敏')).toBeTruthy()
    expect(screen.getByText('输出文件：评审画布.html')).toBeTruthy()

    // Extract sanitized template package
    fireEvent.click(screen.getByRole('button', { name: '提取去敏模板' }))
    await waitFor(() => {
      expect(screen.getByText('不含真实文件')).toBeTruthy()
    })
    expect(screen.getByText('不含敏感字段值')).toBeTruthy()
    expect(screen.getByText('01-设计图纸')).toBeTruthy()
    expect(screen.getByText('02-审查意见')).toBeTruthy()
    expect(screen.getByText('03-对外交付')).toBeTruthy()
  })

  it('supports arrow-key tab navigation across all 4 sections', () => {
    mockWorkHost()
    render(<WorkSuitePage session="sess-1" cursor="cur-1" language="zh" />)

    const exportTab = screen.getByRole('tab', { name: '演示与模板导出' })
    const tasksTab = screen.getByRole('tab', { name: '待办、排期与进度' })
    const calendarTab = screen.getByRole('tab', { name: '日历提醒与后台策略' })
    const reviewTab = screen.getByRole('tab', { name: '审查整改' })

    exportTab.focus()
    fireEvent.keyDown(exportTab, { key: 'ArrowRight' })
    expect(tasksTab.getAttribute('aria-selected')).toBe('true')
    expect(document.activeElement).toBe(tasksTab)

    fireEvent.keyDown(tasksTab, { key: 'ArrowRight' })
    expect(calendarTab.getAttribute('aria-selected')).toBe('true')
    expect(document.activeElement).toBe(calendarTab)

    fireEvent.keyDown(calendarTab, { key: 'End' })
    expect(reviewTab.getAttribute('aria-selected')).toBe('true')
    expect(document.activeElement).toBe(reviewTab)

    fireEvent.keyDown(reviewTab, { key: 'Home' })
    expect(exportTab.getAttribute('aria-selected')).toBe('true')
    expect(document.activeElement).toBe(exportTab)
  })

  it('upgrades a todo to a scheduled task and shows manual default progress basis without altering lifecycle', async () => {
    mockWorkHost({
      workItems: [initialTodoItem],
      upgradedItem: fixture.workItem as WorkItem,
    })

    render(
      <WorkSuitePage session="sess-1" cursor="cur-1" language="zh" initialTab="tasks" />,
    )

    await waitFor(() => {
      expect(screen.getByText('复核总平面尺寸')).toBeTruthy()
    })

    // Progress defaults to manual and explains lifecycle invariance
    expect(screen.getByText(/手动设定为默认模式/)).toBeTruthy()
    expect(screen.getByText(/绝不改变项目生命周期状态/)).toBeTruthy()
    expect(screen.getByText('手动设定')).toBeTruthy()
    expect(screen.getByText('当前进度 40%')).toBeTruthy()
    expect(screen.getByText('进行中')).toBeTruthy()

    // One-click upgrade from todo to task
    const upgradeButton = screen.getByRole('button', { name: '升级为任务' })
    fireEvent.click(upgradeButton)

    await waitFor(() => {
      expect(host).toHaveBeenCalledWith('work_todo_upgrade', {
        version: 1,
        session: 'sess-1',
        cursor: 'cur-1',
        itemId: fixture.workItem.id,
      })
    })

    expect(screen.getByText('核对红线退距')).toBeTruthy()
    expect(screen.getByText('进度 50%')).toBeTruthy()
    expect(screen.getByText('优先级：高')).toBeTruthy()
    expect(screen.getByText('截止日：2026-12-31')).toBeTruthy()
    expect(screen.queryByRole('button', { name: '升级为任务' })).toBeNull()

    // Switching progress calculation mode refreshes summary while keeping lifecycle status
    const modeSelect = screen.getByLabelText('进度计算模式')
    fireEvent.change(modeSelect, { target: { value: 'taskCompletion' } })
    await waitFor(() => {
      expect(screen.getByText('按已完成任务自动汇总')).toBeTruthy()
    })
    expect(screen.getByText('进行中')).toBeTruthy()
  })

  it('shows all background policies OFF by default and missed summary ON by default, and saves updates', async () => {
    mockWorkHost()
    render(
      <WorkSuitePage session="sess-1" cursor="cur-1" language="zh" initialTab="calendar" />,
    )

    await waitFor(() => {
      expect(host).toHaveBeenCalledWith('work_calendar_settings_read', {
        version: 1,
        session: 'sess-1',
      })
    })

    const bgCheckbox = screen.getByLabelText('后台执行与定时提醒') as HTMLInputElement
    const trayCheckbox = screen.getByLabelText('托盘 / 菜单栏驻留') as HTMLInputElement
    const autoStartCheckbox = screen.getByLabelText('开机自动启动') as HTMLInputElement
    const missedCheckbox = screen.getByLabelText('启动时汇总错过提醒') as HTMLInputElement

    expect(bgCheckbox.checked).toBe(false)
    expect(trayCheckbox.checked).toBe(false)
    expect(autoStartCheckbox.checked).toBe(false)
    expect(missedCheckbox.checked).toBe(true)
    expect(screen.getByText('后台能力默认全关')).toBeTruthy()

    // Opt in to tray residency and save
    fireEvent.click(trayCheckbox)
    expect(trayCheckbox.checked).toBe(true)
    fireEvent.click(screen.getByRole('button', { name: '保存日历与后台策略' }))

    await waitFor(() => {
      expect(host).toHaveBeenCalledWith('work_calendar_settings_save', {
        session: 'sess-1',
        settings: {
          version: 1,
          backgroundEnabled: false,
          trayResident: true,
          autoStart: false,
          missedSummaryOnLaunch: true,
        },
      })
    })
    expect(screen.getByText('日历与后台策略已保存。')).toBeTruthy()
  })

  it('renders pinned review snapshot, returned status, linked tasks count, reviewer closure notice, and transitions status', async () => {
    mockWorkHost()
    render(
      <WorkSuitePage
        session="sess-1"
        cursor="cur-1"
        language="zh"
        initialTab="review"
        reviewId={fixture.reviewSession.id}
      />,
    )

    await waitFor(() => {
      expect(screen.getByText('施工图一审')).toBeTruthy()
    })

    expect(
      screen.getByText(`固定送审版本：${fixture.reviewSession.submittedSnapshotId}`),
    ).toBeTruthy()
    expect(screen.getByText('楼梯净宽不足')).toBeTruthy()
    expect(screen.getByText('关联任务 1 个')).toBeTruthy()
    expect(screen.getByText(/完成关联任务不代评审人结案/)).toBeTruthy()

    const commentCard = screen.getByText('楼梯净宽不足').closest('li') as HTMLElement
    expect(commentCard.getAttribute('data-status')).toBe('returned')
    expect(within(commentCard).getByText('退回复改', { selector: 'span' })).toBeTruthy()

    // Transition returned comment to resolved (ready for re-review)
    const statusSelect = within(commentCard).getByLabelText('状态流转')
    fireEvent.change(statusSelect, { target: { value: 'resolved' } })
    fireEvent.click(within(commentCard).getByRole('button', { name: '更新状态' }))

    await waitFor(() => {
      expect(host).toHaveBeenCalledWith('work_review_comment_transition', {
        version: 1,
        session: 'sess-1',
        cursor: 'cur-1',
        reviewId: fixture.reviewSession.id,
        commentId: fixture.reviewSession.comments[0]!.id,
        status: 'resolved',
      })
    })
    expect(commentCard.getAttribute('data-status')).toBe('resolved')
  })

  it('switches between Chinese and English across sections cleanly', async () => {
    mockWorkHost()

    function BilingualHost() {
      const [language, setLanguage] = useState<WorkLanguage>('zh')
      return (
        <WorkSuitePage
          session="sess-1"
          cursor="cur-1"
          language={language}
          onLanguageChange={setLanguage}
          initialCanvasExport={fixture.canvasExport as CanvasExportResult}
          initialTemplatePackage={fixture.templatePackage as TemplatePackage}
        />
      )
    }

    render(<BilingualHost />)
    expect(screen.getByText('模板、工作项与审查中心')).toBeTruthy()
    expect(screen.getByText('已排除私密项 1 条')).toBeTruthy()

    // Switch to English
    fireEvent.click(screen.getByRole('button', { name: 'EN' }))
    expect(screen.getByText('Templates, Work Items & Review Hub')).toBeTruthy()
    expect(screen.getByRole('tab', { name: 'Presentation & Templates' })).toBeTruthy()
    expect(screen.getByRole('tab', { name: 'Todos, Schedule & Progress' })).toBeTruthy()
    expect(screen.getByRole('tab', { name: 'Calendar & Background Policy' })).toBeTruthy()
    expect(screen.getByRole('tab', { name: 'Review & Remediation' })).toBeTruthy()
    expect(screen.getByText('Excluded 1 private')).toBeTruthy()
    expect(screen.getByText('No real files included')).toBeTruthy()

    // Switch to Review tab in English and verify closure notice
    fireEvent.click(screen.getByRole('tab', { name: 'Review & Remediation' }))
    await waitFor(() => {
      expect(
        screen.getByText(/Completing linked tasks does not close a review comment/),
      ).toBeTruthy()
    })

    // Switch back to Chinese
    fireEvent.click(screen.getByRole('button', { name: '中文' }))
    expect(screen.getByText('模板、工作项与审查中心')).toBeTruthy()
  })

  it('disables write actions and shows read-only banner when readOnly is true', () => {
    mockWorkHost()
    render(
      <WorkSuitePage
        session="sess-1"
        cursor="cur-1"
        language="zh"
        readOnly
        initialWorkItems={[initialTodoItem]}
        initialProgressSummary={fixture.progressSummary as ProgressSummary}
      />,
    )

    expect(screen.getByText(/当前为只读或资料整理模式/)).toBeTruthy()
    expect(
      (screen.getByRole('button', { name: '执行离线导出' }) as HTMLButtonElement).disabled,
    ).toBe(true)
    expect(
      (screen.getByRole('button', { name: '提取去敏模板' }) as HTMLButtonElement).disabled,
    ).toBe(true)

    fireEvent.click(screen.getByRole('tab', { name: '待办、排期与进度' }))
    expect(
      (screen.getByRole('button', { name: '升级为任务' }) as HTMLButtonElement).disabled,
    ).toBe(true)
  })

  it('supports uncontrolled language toggling and inline validation errors without invoking host', () => {
    mockWorkHost()
    render(<WorkSuitePage session="sess-1" cursor="cur-1" />)

    // Empty output name validation
    fireEvent.change(screen.getByLabelText('输出文件名'), { target: { value: '../bad.html' } })
    fireEvent.click(screen.getByRole('button', { name: '执行离线导出' }))
    expect(screen.getByRole('alert').textContent).toContain('文件名不能为空')

    // Empty template name validation
    fireEvent.change(screen.getByLabelText('模板名称'), { target: { value: '   ' } })
    fireEvent.click(screen.getByRole('button', { name: '提取去敏模板' }))
    expect(screen.getByText('请输入有效的模板名称。')).toBeTruthy()
    expect(host).not.toHaveBeenCalled()

    // Uncontrolled language toggle works without onLanguageChange prop
    fireEvent.click(screen.getByRole('button', { name: 'EN' }))
    expect(screen.getByText('Templates, Work Items & Review Hub')).toBeTruthy()
    fireEvent.click(screen.getByRole('button', { name: '中文' }))
    expect(screen.getByText('模板、工作项与审查中心')).toBeTruthy()
  })
})
