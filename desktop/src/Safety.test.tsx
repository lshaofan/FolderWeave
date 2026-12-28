// @vitest-environment jsdom
import { useState } from 'react'
import { cleanup, fireEvent, render, screen, waitFor, within } from '@testing-library/react'
import { afterEach, describe, expect, it, vi } from 'vitest'
import { invoke } from '@tauri-apps/api/core'
import fixture from '../../tests/safety-v1.json'
import {
  checkOutputGuard,
  HEALTH_ISSUE_KINDS,
  readHistorySummary,
  readSnapshotPolicy,
  readTrashSummary,
  restoreSnapshotAsNew,
  runHealthCheck,
  saveSnapshotPolicy,
  type HealthReport,
  type HistorySummary,
  type OutputCheckResult,
  type SnapshotPolicy,
  type TrashSummary,
} from './bridge/safety'
import { SafetyCenter, type SnapshotRestoreOption } from './SafetyCenter'
import type { SafetyLanguage } from './SafetyCopy'

vi.mock('@tauri-apps/api/core', () => ({ invoke: vi.fn() }))
const host = vi.mocked(invoke)

const sampleSnapshots: SnapshotRestoreOption[] = [
  { id: 'snap-001', fileName: '方案.pdf', path: ['设计', '方案.pdf'], protected: true },
  { id: 'snap-002', fileName: '合同.docx', path: ['商务', '合同.docx'], protected: true },
]

function mockSafetyHost(overrides?: {
  snapshotPolicy?: SnapshotPolicy
  healthReport?: HealthReport
  outputCheck?: OutputCheckResult
  trashSummary?: TrashSummary
  histories?: HistorySummary
}) {
  const snapshotPolicy = overrides?.snapshotPolicy ?? (fixture.snapshotPolicy as SnapshotPolicy)
  const healthReport = overrides?.healthReport ?? (fixture.healthReport as HealthReport)
  const outputCheck = overrides?.outputCheck ?? (fixture.outputCheck as OutputCheckResult)
  const trashSummary = overrides?.trashSummary ?? (fixture.trashSummary as TrashSummary)
  const histories = overrides?.histories ?? (fixture.histories as HistorySummary)

  host.mockImplementation(async (command, args) => {
    if (command === 'safety_snapshot_policy_read') return snapshotPolicy
    if (command === 'safety_snapshot_policy_save') {
      const { policy } = args as { policy: SnapshotPolicy }
      return policy
    }
    if (command === 'safety_snapshot_restore_as_new') {
      const { snapshotId, destName } = args as { snapshotId: string; destName: string }
      return {
        version: 1,
        snapshotId,
        destName,
        destPath: ['设计', destName],
        bytesWritten: 4096,
        originalUntouched: true,
      }
    }
    if (command === 'safety_health_check') return healthReport
    if (command === 'safety_output_guard_check') return outputCheck
    if (command === 'safety_trash_summary') return trashSummary
    if (command === 'safety_history_summary') return histories
    throw new Error(`unexpected command ${String(command)}`)
  })
}

afterEach(() => {
  cleanup()
  vi.resetAllMocks()
})

describe('safety bridge contracts (v1)', () => {
  it('matches tests/safety-v1.json across all 7 safety commands', async () => {
    mockSafetyHost()

    const policy = await readSnapshotPolicy('sess-1')
    expect(policy).toEqual(fixture.snapshotPolicy)
    expect(host).toHaveBeenCalledWith('safety_snapshot_policy_read', {
      version: 1,
      session: 'sess-1',
    })

    const saved = await saveSnapshotPolicy('sess-1', fixture.snapshotPolicy as SnapshotPolicy)
    expect(saved).toEqual(fixture.snapshotPolicy)
    expect(host).toHaveBeenCalledWith('safety_snapshot_policy_save', {
      session: 'sess-1',
      policy: fixture.snapshotPolicy,
    })

    const restored = await restoreSnapshotAsNew('sess-1', 'cur-1', 'snap-001', '方案_副本.pdf')
    expect(restored).toEqual({
      version: 1,
      snapshotId: 'snap-001',
      destName: '方案_副本.pdf',
      destPath: ['设计', '方案_副本.pdf'],
      bytesWritten: 4096,
      originalUntouched: true,
    })
    expect(host).toHaveBeenCalledWith('safety_snapshot_restore_as_new', {
      version: 1,
      session: 'sess-1',
      cursor: 'cur-1',
      snapshotId: 'snap-001',
      destName: '方案_副本.pdf',
    })

    const health = await runHealthCheck('sess-1', 'cur-1')
    expect(health).toEqual(fixture.healthReport)
    expect(health.issues).toHaveLength(8)
    expect(host).toHaveBeenCalledWith('safety_health_check', {
      version: 1,
      session: 'sess-1',
      cursor: 'cur-1',
    })

    const guard = await checkOutputGuard('sess-1', 'cur-1', { target: 'delivery' })
    expect(guard).toEqual(fixture.outputCheck)
    expect(host).toHaveBeenCalledWith('safety_output_guard_check', {
      version: 1,
      session: 'sess-1',
      cursor: 'cur-1',
      policy: expect.objectContaining({ version: 1, target: 'delivery', excludePrivate: true }),
    })

    const trash = await readTrashSummary('sess-1')
    expect(trash).toEqual(fixture.trashSummary)
    expect(host).toHaveBeenCalledWith('safety_trash_summary', {
      version: 1,
      session: 'sess-1',
    })

    const histories = await readHistorySummary('sess-1', 'cur-1')
    expect(histories).toEqual(fixture.histories)
    expect(host).toHaveBeenCalledWith('safety_history_summary', {
      version: 1,
      session: 'sess-1',
      cursor: 'cur-1',
    })
  })

  it('rejects unsupported protocol versions with UNSUPPORTED_VERSION', async () => {
    host.mockResolvedValue({ version: 2 })

    await expect(readSnapshotPolicy('sess-1')).rejects.toEqual({ code: 'UNSUPPORTED_VERSION' })
    await expect(
      saveSnapshotPolicy('sess-1', fixture.snapshotPolicy as SnapshotPolicy),
    ).rejects.toEqual({ code: 'UNSUPPORTED_VERSION' })
    await expect(
      restoreSnapshotAsNew('sess-1', 'cur-1', 'snap-001', 'copy.pdf'),
    ).rejects.toEqual({ code: 'UNSUPPORTED_VERSION' })
    await expect(runHealthCheck('sess-1', 'cur-1')).rejects.toEqual({
      code: 'UNSUPPORTED_VERSION',
    })
    await expect(checkOutputGuard('sess-1', 'cur-1', { target: 'export' })).rejects.toEqual({
      code: 'UNSUPPORTED_VERSION',
    })
    await expect(readTrashSummary('sess-1')).rejects.toEqual({ code: 'UNSUPPORTED_VERSION' })
    await expect(readHistorySummary('sess-1', 'cur-1')).rejects.toEqual({
      code: 'UNSUPPORTED_VERSION',
    })

    // Also rejects unsupported input versions before calling host
    host.mockClear()
    await expect(
      saveSnapshotPolicy('sess-1', {
        ...(fixture.snapshotPolicy as SnapshotPolicy),
        version: 99,
      }),
    ).rejects.toEqual({ code: 'UNSUPPORTED_VERSION' })
    await expect(
      checkOutputGuard('sess-1', 'cur-1', { version: 3, target: 'export' }),
    ).rejects.toEqual({ code: 'UNSUPPORTED_VERSION' })
    expect(host).not.toHaveBeenCalled()
  })

  it('validates restoreSnapshotAsNew parameters before invoking host', async () => {
    await expect(restoreSnapshotAsNew('sess-1', 'cur-1', '', 'copy.pdf')).rejects.toEqual({
      code: 'INVALID_SNAPSHOT_ID',
    })
    await expect(restoreSnapshotAsNew('sess-1', 'cur-1', 'snap-1', '   ')).rejects.toEqual({
      code: 'INVALID_DEST_NAME',
    })
    await expect(restoreSnapshotAsNew('sess-1', 'cur-1', 'snap-1', '../evil.pdf')).rejects.toEqual({
      code: 'INVALID_DEST_NAME',
    })
    await expect(restoreSnapshotAsNew('sess-1', 'cur-1', 'snap-1', 'a\\b.pdf')).rejects.toEqual({
      code: 'INVALID_DEST_NAME',
    })
    expect(host).not.toHaveBeenCalled()
  })
})

describe('SafetyCenter UI (C07-C15)', () => {
  it('renders snapshot restore validation, auto-snapshot default OFF, quota defaults, and protected notice without modals', async () => {
    mockSafetyHost()
    const { container } = render(
      <SafetyCenter
        session="sess-1"
        cursor="cur-1"
        language="zh"
        snapshots={sampleSnapshots}
      />,
    )

    // No dialogs / modals anywhere
    expect(container.querySelector('dialog')).toBeNull()
    expect(screen.queryByRole('dialog')).toBeNull()

    await waitFor(() => {
      expect(host).toHaveBeenCalledWith('safety_snapshot_policy_read', {
        version: 1,
        session: 'sess-1',
      })
    })

    // Auto snapshots default OFF with clear badge and protected items explanation
    const autoCheckbox = screen.getByLabelText('启用自动快照') as HTMLInputElement
    expect(autoCheckbox.checked).toBe(false)
    expect(screen.getByText('自动快照已关闭')).toBeTruthy()
    expect(screen.getByText(/永不自动清理/)).toBeTruthy()
    expect(screen.getByText(/绝不覆盖原件/)).toBeTruthy()

    // Default quota values: 5 GB, 200 MB, 20 per file, 30 days
    expect((screen.getByLabelText('单项目上限 (GB)') as HTMLInputElement).value).toBe('5')
    expect((screen.getByLabelText('单文件上限 (MB)') as HTMLInputElement).value).toBe('200')
    expect((screen.getByLabelText('每文件最多保留 (个)') as HTMLInputElement).value).toBe('20')
    expect((screen.getByLabelText('自动保留期限 (天)') as HTMLInputElement).value).toBe('30')

    // Trigger checkboxes disabled while auto snapshot is OFF
    expect((screen.getByLabelText('稳定保存后触发') as HTMLInputElement).disabled).toBe(true)

    // Enable auto snapshots, enable trigger, and save
    fireEvent.click(autoCheckbox)
    expect(autoCheckbox.checked).toBe(true)
    const onFinalCheckbox = screen.getByLabelText('设为定稿时触发') as HTMLInputElement
    expect(onFinalCheckbox.disabled).toBe(false)
    fireEvent.click(onFinalCheckbox)
    fireEvent.click(screen.getByRole('button', { name: '保存快照策略' }))

    await waitFor(() => {
      expect(host).toHaveBeenCalledWith('safety_snapshot_policy_save', {
        session: 'sess-1',
        policy: expect.objectContaining({
          version: 1,
          enabled: true,
          projectLimitBytes: 5368709120,
          fileLimitBytes: 209715200,
          maxPerFile: 20,
          retentionDays: 30,
          triggers: expect.objectContaining({ onSetFinal: true }),
        }),
      })
    })
    expect(screen.getByText('快照策略已保存。')).toBeTruthy()

    // Restore-as-new input validation: empty, invalid path, same name as original, then valid
    const destInput = screen.getByLabelText('另存新文件名')
    const restoreBtn = screen.getByRole('button', { name: '另存为新文件' })

    fireEvent.click(restoreBtn)
    expect(screen.getByRole('alert').textContent).toContain('请输入新文件名')

    fireEvent.change(destInput, { target: { value: '../覆盖.pdf' } })
    fireEvent.click(restoreBtn)
    expect(screen.getByRole('alert').textContent).toContain('路径分隔符')

    fireEvent.change(destInput, { target: { value: '方案.pdf' } })
    fireEvent.click(restoreBtn)
    expect(screen.getByRole('alert').textContent).toContain('不能与原件重名')

    fireEvent.change(destInput, { target: { value: '方案_恢复副本.pdf' } })
    fireEvent.click(restoreBtn)

    await waitFor(() => {
      expect(host).toHaveBeenCalledWith('safety_snapshot_restore_as_new', {
        version: 1,
        session: 'sess-1',
        cursor: 'cur-1',
        snapshotId: 'snap-001',
        destName: '方案_恢复副本.pdf',
      })
    })
    expect(screen.getByText('已另存为「方案_恢复副本.pdf」，原件未改动。')).toBeTruthy()
  })

  it('renders all 8 health issue categories, offline-volume distinction, reclaimable space, and repair actions', async () => {
    const reportWithReclaimable: HealthReport = {
      version: 1,
      reclaimableBytes: 15 * 1024 * 1024,
      issues: (fixture.healthReport as HealthReport).issues.map((issue) =>
        issue.kind === 'duplicate'
          ? { ...issue, reclaimableBytes: 15 * 1024 * 1024, referenceCount: 2 }
          : issue,
      ),
    }
    mockSafetyHost({ healthReport: reportWithReclaimable })
    const onHealthAction = vi.fn()

    const { container } = render(
      <SafetyCenter
        session="sess-1"
        cursor="cur-1"
        language="zh"
        initialTab="health"
        onHealthAction={onHealthAction}
      />,
    )

    await waitFor(() => {
      expect(screen.getByText('发现 8 项待核对')).toBeTruthy()
    })

    // Reclaimable space and no-auto-delete boundary
    expect(screen.getByText('可释放空间 15 MB')).toBeTruthy()
    expect(screen.getByText(/禁止自动删除原件/)).toBeTruthy()

    // All 8 issue groups present with exact fixture labels
    for (const kind of HEALTH_ISSUE_KINDS) {
      const group = container.querySelector(`[data-issue-kind="${kind}"]`)
      expect(group).not.toBeNull()
    }

    const offlineGroup = container.querySelector('[data-issue-kind="volumeOffline"]') as HTMLElement
    expect(within(offlineGroup).getByText('卷离线（不误判丢失）')).toBeTruthy()
    expect(within(offlineGroup).getByText('外接盘/图纸.dwg')).toBeTruthy()
    expect(within(offlineGroup).getByText(/不按丢失删除/)).toBeTruthy()

    const duplicateGroup = container.querySelector('[data-issue-kind="duplicate"]') as HTMLElement
    expect(within(duplicateGroup).getByText('重复副本')).toBeTruthy()
    expect(within(duplicateGroup).getByText('被引用 2 次')).toBeTruthy()

    const reviewDupBtn = within(duplicateGroup).getByRole('button', { name: '核对重复项' })
    fireEvent.click(reviewDupBtn)
    await waitFor(() => {
      expect(onHealthAction).toHaveBeenCalledWith(
        expect.objectContaining({ kind: 'duplicate', targetId: 'dup1', action: 'reviewDuplicates' }),
      )
    })
    expect(screen.getByText('已发起「核对重复项」：重复副本')).toBeTruthy()
  })

  it('renders unified trash 30-day retention, disabled-delete boundary, and 3 distinct history columns', async () => {
    mockSafetyHost()

    const { container } = render(
      <SafetyCenter session="sess-1" cursor="cur-1" language="zh" initialTab="history" />,
    )

    await waitFor(() => {
      expect(screen.getByText('保留 30 天')).toBeTruthy()
    })

    // Delete disabled when canDelete is false
    const deleteBtn = screen.getByRole('button', { name: '移到回收站' }) as HTMLButtonElement
    expect(deleteBtn.disabled).toBe(true)
    expect(screen.getAllByText('当前无法可靠恢复，已禁止删除原件。').length).toBeGreaterThanOrEqual(1)
    expect(screen.getByText('回收站暂无文件。')).toBeTruthy()

    // Three separated history columns with exact fixture counts
    const editLane = container.querySelector('[data-history-lane="editUndo"]') as HTMLElement
    const fileOpLane = container.querySelector('[data-history-lane="fileOpLog"]') as HTMLElement
    const businessLane = container.querySelector(
      '[data-history-lane="businessTimeline"]',
    ) as HTMLElement

    expect(within(editLane).getByText('编辑撤销历史')).toBeTruthy()
    expect(within(editLane).getByText('2 条记录')).toBeTruthy()

    expect(within(fileOpLane).getByText('可恢复磁盘操作日志')).toBeTruthy()
    expect(within(fileOpLane).getByText('1 条记录')).toBeTruthy()

    expect(within(businessLane).getByText('业务活动时间线')).toBeTruthy()
    expect(within(businessLane).getByText('3 条记录')).toBeTruthy()
  })

  it('blocks output button on private reference leak, shows stripped metadata, and enables output when allowed', async () => {
    mockSafetyHost()
    const onConfirmOutput = vi.fn()

    render(
      <SafetyCenter
        session="sess-1"
        cursor="cur-1"
        language="zh"
        initialTab="output"
        onConfirmOutput={onConfirmOutput}
      />,
    )

    await waitFor(() => {
      expect(screen.getByRole('alert')).toBeTruthy()
    })

    // Alert, PRIVATE_REFERENCE_LEAK, excluded count, and all 3 stripped metadata fields
    expect(screen.getByRole('alert').textContent).toContain('已拦截输出')
    expect(screen.getByText(/PRIVATE_REFERENCE_LEAK/)).toBeTruthy()
    expect(screen.getByText('已自动排除 1 项')).toBeTruthy()
    expect(screen.getByText('绝对路径（absolutePath）')).toBeTruthy()
    expect(screen.getByText('GPS 定位元数据（gps）')).toBeTruthy()
    expect(screen.getByText('内部备注（internalNotes）')).toBeTruthy()

    // Confirm output button strictly disabled when blocked
    const confirmBtn = screen.getByRole('button', { name: '确认执行输出' }) as HTMLButtonElement
    expect(confirmBtn.disabled).toBe(true)
    expect(screen.getByText('预检未通过，已禁用输出按钮。')).toBeTruthy()
    fireEvent.click(confirmBtn)
    expect(onConfirmOutput).not.toHaveBeenCalled()

    // Re-run guard when allowed=true -> output button becomes enabled
    const allowedCheck: OutputCheckResult = {
      version: 1,
      allowed: true,
      blockedReasons: [],
      excludedCount: 1,
      strippedMetadata: ['absolutePath', 'gps', 'internalNotes'],
    }
    mockSafetyHost({ outputCheck: allowedCheck })
    fireEvent.click(screen.getByRole('button', { name: '执行输出预检' }))

    await waitFor(() => {
      expect(screen.getByText('输出预检通过，可继续输出。')).toBeTruthy()
    })
    expect(confirmBtn.disabled).toBe(false)
    fireEvent.click(confirmBtn)
    await waitFor(() => {
      expect(onConfirmOutput).toHaveBeenCalledWith(allowedCheck)
    })
  })

  it('supports keyboard tab switching and zh/en bilingual toggle across all sections', async () => {
    mockSafetyHost()

    function Wrapper() {
      const [lang, setLang] = useState<SafetyLanguage>('zh')
      return (
        <SafetyCenter
          session="sess-1"
          cursor="cur-1"
          language={lang}
          onLanguageChange={setLang}
        />
      )
    }

    render(<Wrapper />)
    await waitFor(() => {
      expect(screen.getByRole('heading', { name: '安全文件管理中心' })).toBeTruthy()
    })

    // Keyboard ArrowRight switches tab from snapshots -> health
    const snapTab = screen.getByRole('tab', { name: '快照恢复与配额' })
    fireEvent.keyDown(snapTab, { key: 'ArrowRight' })
    await waitFor(() => {
      expect(screen.getByText('发现 8 项待核对')).toBeTruthy()
    })

    // Toggle zh -> en
    fireEvent.click(screen.getByRole('button', { name: 'EN' }))
    expect(screen.getByRole('heading', { name: 'Safety File Center' })).toBeTruthy()
    expect(screen.getByRole('tab', { name: 'Duplicates & Health' })).toBeTruthy()
    expect(screen.getByText('8 issues to review')).toBeTruthy()
    expect(screen.getByText('Volume offline (not missing)')).toBeTruthy()
    expect(screen.getByText(/Never auto-deletes originals/)).toBeTruthy()

    // Switch to Output tab in English
    fireEvent.click(screen.getByRole('tab', { name: 'Output Privacy Guard' }))
    await waitFor(() => {
      expect(screen.getByText(/Output blocked/)).toBeTruthy()
    })
    expect(screen.getByText('Absolute path (absolutePath)')).toBeTruthy()
    expect((screen.getByRole('button', { name: 'Confirm output' }) as HTMLButtonElement).disabled).toBe(
      true,
    )

    // Toggle back en -> zh
    fireEvent.click(screen.getByRole('button', { name: '中文' }))
    expect(screen.getByRole('heading', { name: '安全文件管理中心' })).toBeTruthy()
  })

  it('rejects invalid quota inputs, supports trash item restore, enforces readOnly, and reports SESSION_EXPIRED', async () => {
    const trashWithItem: TrashSummary = {
      version: 1,
      retentionDays: 30,
      canDelete: true,
      items: [
        {
          id: 'tr-1',
          label: '旧版报价.xlsx',
          originalPath: ['报价', '旧版报价.xlsx'],
          deletedAtMs: 1700000000000,
          sizeBytes: 2048,
          source: 'managed',
        },
      ],
    }
    mockSafetyHost({ trashSummary: trashWithItem })
    const onRestoreTrashItem = vi.fn()

    render(
      <SafetyCenter
        session="sess-1"
        cursor="cur-1"
        language="zh"
        initialTab="snapshots"
        onRestoreTrashItem={onRestoreTrashItem}
      />,
    )

    await waitFor(() => {
      expect((screen.getByLabelText('单项目上限 (GB)') as HTMLInputElement).value).toBe('5')
    })

    // Invalid quota input (0 GB) fails validation locally without calling save
    fireEvent.change(screen.getByLabelText('单项目上限 (GB)'), { target: { value: '0' } })
    fireEvent.click(screen.getByRole('button', { name: '保存快照策略' }))
    expect(screen.getByRole('alert').textContent).toContain('正数限额')
    expect(host).not.toHaveBeenCalledWith('safety_snapshot_policy_save', expect.anything())

    // Switch to Trash & History tab and restore item
    fireEvent.click(screen.getByRole('tab', { name: '回收站与三类历史' }))
    await waitFor(() => {
      expect(screen.getByText('旧版报价.xlsx')).toBeTruthy()
    })
    expect(screen.getByText('织档托管')).toBeTruthy()
    fireEvent.click(screen.getByRole('button', { name: '恢复文件' }))
    await waitFor(() => {
      expect(onRestoreTrashItem).toHaveBeenCalledWith(trashWithItem.items[0])
    })
    expect(screen.getByText(/已发起恢复「旧版报价.xlsx」/)).toBeTruthy()

    cleanup()
    vi.resetAllMocks()

    // Read-only mode + SESSION_EXPIRED callback
    const onExpired = vi.fn()
    host.mockRejectedValue({ code: 'SESSION_EXPIRED' })
    render(
      <SafetyCenter
        session="sess-expired"
        cursor="cur-1"
        language="zh"
        readOnly
        onExpired={onExpired}
      />,
    )
    expect(screen.getByText(/禁止修改策略或写入磁盘原件/)).toBeTruthy()
    expect((screen.getByRole('button', { name: '保存快照策略' }) as HTMLButtonElement).disabled).toBe(
      true,
    )
    await waitFor(() => {
      expect(onExpired).toHaveBeenCalledTimes(1)
    })
  })

  it('loads health, trash/history, and output guard without folder cursor and forwards optional projectId', async () => {
    mockSafetyHost()

    render(
      <SafetyCenter
        session="sess-hub"
        cursor=""
        projectId="proj-42"
        language="zh"
        initialTab="health"
      />,
    )

    await waitFor(() => {
      expect(host).toHaveBeenCalledWith('safety_health_check', {
        version: 1,
        session: 'sess-hub',
        cursor: '',
        projectId: 'proj-42',
      })
    })

    fireEvent.click(screen.getByRole('tab', { name: '回收站与三类历史' }))
    await waitFor(() => {
      expect(host).toHaveBeenCalledWith('safety_history_summary', {
        version: 1,
        session: 'sess-hub',
        cursor: '',
        projectId: 'proj-42',
      })
      expect(host).toHaveBeenCalledWith('safety_trash_summary', {
        version: 1,
        session: 'sess-hub',
      })
    })

    fireEvent.click(screen.getByRole('tab', { name: '输出前隐私预检' }))
    await waitFor(() => {
      expect(host).toHaveBeenCalledWith('safety_output_guard_check', {
        version: 1,
        session: 'sess-hub',
        cursor: '',
        projectId: 'proj-42',
        policy: expect.objectContaining({ version: 1, excludePrivate: true }),
      })
    })
  })

  it('keeps trash summary visible when history summary fails and maps host error codes & output reasons', async () => {
    const trashWithItem: TrashSummary = {
      version: 1,
      retentionDays: 30,
      canDelete: false,
      items: [
        {
          id: 'tr-partial',
          label: '草稿清单.xlsx',
          originalPath: ['商务', '草稿清单.xlsx'],
          deletedAtMs: 1700000000000,
          sizeBytes: 1024,
          source: 'managed',
        },
      ],
    }

    host.mockImplementation(async (command) => {
      if (command === 'safety_trash_summary') return trashWithItem
      if (command === 'safety_history_summary') throw { code: 'INVALID_PROJECT' }
      if (command === 'safety_output_guard_check') {
        return {
          version: 1,
          allowed: false,
          blockedReasons: ['REVOKED_OR_UNKNOWN_SOURCE', 'TARGET_OCCUPIED'],
          excludedCount: 0,
          strippedMetadata: [],
        } satisfies OutputCheckResult
      }
      throw new Error(`unexpected command ${String(command)}`)
    })

    render(<SafetyCenter session="sess-1" cursor="" language="zh" initialTab="history" />)

    await waitFor(() => {
      expect(screen.getByText('草稿清单.xlsx')).toBeTruthy()
      expect(screen.getByRole('alert').textContent).toContain('当前项目不存在或尚未初始化')
    })

    fireEvent.click(screen.getByRole('tab', { name: '输出前隐私预检' }))
    await waitFor(() => {
      expect(screen.getByText(/来源目录离线、已撤权或未知/)).toBeTruthy()
      expect(screen.getByText(/输出目标路径已存在/)).toBeTruthy()
    })
  })

  it('discards stale health response when target projectId changes', async () => {
    let resolveFirst: ((report: HealthReport) => void) | null = null
    host.mockImplementation(async (command, args) => {
      if (command === 'safety_health_check') {
        const { projectId } = args as { projectId?: string }
        if (projectId === 'proj-old') {
          return new Promise<HealthReport>((resolve) => {
            resolveFirst = resolve
          })
        }
        return {
          version: 1,
          issues: [
            {
              kind: 'duplicate',
              targetId: 'dup-new',
              label: '新项目重复件.pdf',
              action: 'reviewDuplicates',
            },
          ],
        }
      }
      throw new Error(`unexpected command ${String(command)}`)
    })

    const { rerender } = render(
      <SafetyCenter
        session="sess-1"
        cursor=""
        projectId="proj-old"
        language="zh"
        initialTab="health"
      />,
    )

    await waitFor(() => {
      expect(resolveFirst).not.toBeNull()
    })

    rerender(
      <SafetyCenter
        session="sess-1"
        cursor=""
        projectId="proj-new"
        language="zh"
        initialTab="health"
      />,
    )

    await waitFor(() => {
      expect(screen.getByText('新项目重复件.pdf')).toBeTruthy()
    })

    // 迟到的旧项目响应必须被丢弃，不能覆盖当前项目内容
    resolveFirst!({
      version: 1,
      issues: [
        {
          kind: 'missing',
          targetId: 'miss-old',
          label: '旧项目失联件.pdf',
          action: 'reconnect',
        },
      ],
    })

    await waitFor(() => {
      expect(screen.getByText('新项目重复件.pdf')).toBeTruthy()
      expect(screen.queryByText('旧项目失联件.pdf')).toBeNull()
    })
  })

  it('handles real host STALE_SESSION (deduped) and STALE_PAGE codes, null rejections without retry loops, and invalidates stale output checks', async () => {
    const onExpired = vi.fn()
    host.mockRejectedValue({ code: 'STALE_SESSION' })

    render(
      <SafetyCenter
        session="sess-stale"
        cursor=""
        language="zh"
        initialTab="history"
        onExpired={onExpired}
      />,
    )

    await waitFor(() => {
      expect(screen.getByRole('alert').textContent).toContain('当前会话已过期')
    })
    expect(onExpired).toHaveBeenCalledTimes(1)

    cleanup()
    vi.resetAllMocks()

    // STALE_PAGE 映射到清晰提示；undefined 拒绝也不得触发无限重试
    let historyCalls = 0
    host.mockImplementation(async (command) => {
      if (command === 'safety_health_check') throw { code: 'STALE_PAGE' }
      if (command === 'safety_trash_summary') return Promise.reject(undefined)
      if (command === 'safety_history_summary') {
        historyCalls += 1
        return {
          version: 1,
          editUndoCount: 0,
          fileOpLogCount: 2,
          businessTimelineCount: 5,
        } satisfies HistorySummary
      }
      throw new Error(`unexpected command ${String(command)}`)
    })

    render(<SafetyCenter session="sess-1" cursor="old-cursor" language="zh" initialTab="health" />)
    await waitFor(() => {
      expect(screen.getByRole('alert').textContent).toContain('当前目录视图已失效')
    })

    fireEvent.click(screen.getByRole('tab', { name: '回收站与三类历史' }))
    await waitFor(() => {
      expect(screen.getByText('5 条记录')).toBeTruthy()
      expect(screen.getByRole('alert').textContent).toContain('读取数据失败')
    })
    expect(historyCalls).toBe(1)

    cleanup()
    vi.resetAllMocks()

    // 输出预检：修改策略立即作废旧通过态、重新预检失败清除旧通过态、切项目重置隐私策略、无 onConfirmOutput 时禁用确认
    let allowFirst = true
    const sentPolicies: Array<Record<string, unknown>> = []
    host.mockImplementation(async (command, args) => {
      if (command === 'safety_output_guard_check') {
        const { policy } = args as { policy: Record<string, unknown> }
        sentPolicies.push(policy)
        if (allowFirst) {
          allowFirst = false
          return {
            version: 1,
            allowed: true,
            blockedReasons: [],
            excludedCount: 0,
            strippedMetadata: ['absolutePath'],
          } satisfies OutputCheckResult
        }
        throw { code: 'STORAGE_ERROR' }
      }
      throw new Error(`unexpected command ${String(command)}`)
    })

    const onConfirmOutput = vi.fn()
    const { rerender } = render(
      <SafetyCenter
        session="sess-1"
        cursor=""
        projectId="proj-a"
        language="zh"
        initialTab="output"
        onConfirmOutput={onConfirmOutput}
      />,
    )

    await waitFor(() => {
      expect(screen.getByText('输出预检通过，可继续输出。')).toBeTruthy()
    })
    expect(
      (screen.getByRole('button', { name: '确认执行输出' }) as HTMLButtonElement).disabled,
    ).toBe(false)

    // 修改开关后旧通过结果立刻作废，不能继续点击确认
    fireEvent.click(screen.getByLabelText('默认排除私密对象与未获权来源'))
    expect(screen.queryByText('输出预检通过，可继续输出。')).toBeNull()
    expect(screen.queryByRole('button', { name: '确认执行输出' })).toBeNull()

    // 手动重新检查失败时只显示错误，不残留通过状态
    fireEvent.click(screen.getByRole('button', { name: '执行输出预检' }))
    await waitFor(() => {
      expect(screen.getByRole('alert').textContent).toContain('读取本地工作空间数据失败')
    })
    expect(screen.queryByText('输出预检通过，可继续输出。')).toBeNull()

    // 切换到项目 B 时隐私策略必须复位为默认 excludePrivate=true，且无 onConfirmOutput 时禁用确认按钮
    allowFirst = true
    rerender(
      <SafetyCenter
        session="sess-1"
        cursor=""
        projectId="proj-b"
        language="zh"
        initialTab="output"
      />,
    )
    await waitFor(() => {
      expect(screen.getByText('输出预检通过，可继续输出。')).toBeTruthy()
    })
    expect(sentPolicies[sentPolicies.length - 1]).toEqual(
      expect.objectContaining({ excludePrivate: true }),
    )
    expect(
      (screen.getByRole('button', { name: '确认执行输出' }) as HTMLButtonElement).disabled,
    ).toBe(true)
  })

  it('rejects empty or blank explicit projectId in bridge and prevents duplicate output confirmation', async () => {
    await expect(runHealthCheck('sess-1', '', '')).rejects.toEqual({ code: 'INVALID_PROJECT' })
    await expect(runHealthCheck('sess-1', '', '   ')).rejects.toEqual({ code: 'INVALID_PROJECT' })
    await expect(readHistorySummary('sess-1', '', '')).rejects.toEqual({ code: 'INVALID_PROJECT' })
    await expect(checkOutputGuard('sess-1', '', { target: 'export' }, ' ')).rejects.toEqual({
      code: 'INVALID_PROJECT',
    })
    expect(host).not.toHaveBeenCalled()

    let releaseConfirm: (() => void) | null = null
    const onConfirmOutput = vi.fn(
      () =>
        new Promise<void>((resolve) => {
          releaseConfirm = resolve
        }),
    )
    mockSafetyHost({
      outputCheck: {
        version: 1,
        allowed: true,
        blockedReasons: [],
        excludedCount: 0,
        strippedMetadata: [],
      },
    })

    render(
      <SafetyCenter
        session="sess-1"
        cursor=""
        language="zh"
        initialTab="output"
        onConfirmOutput={onConfirmOutput}
      />,
    )

    const confirmBtn = await screen.findByRole('button', { name: '确认执行输出' })
    fireEvent.click(confirmBtn)
    fireEvent.click(confirmBtn)
    expect(onConfirmOutput).toHaveBeenCalledTimes(1)
    releaseConfirm!()
    await waitFor(() => {
      expect(screen.getByText('已按当前脱敏策略提交输出。')).toBeTruthy()
    })

    // 从未传 projectId 切换为显式空串 projectId="" 时必须重置旧通过态并报 INVALID_PROJECT
    cleanup()
    vi.resetAllMocks()
    const onConfirmAfterEmpty = vi.fn()
    mockSafetyHost({
      outputCheck: {
        version: 1,
        allowed: true,
        blockedReasons: [],
        excludedCount: 0,
        strippedMetadata: [],
      },
    })
    const { rerender } = render(
      <SafetyCenter
        session="sess-1"
        cursor=""
        language="zh"
        initialTab="output"
        onConfirmOutput={onConfirmAfterEmpty}
      />,
    )
    await screen.findByText('输出预检通过，可继续输出。')
    rerender(
      <SafetyCenter
        session="sess-1"
        cursor=""
        projectId=""
        language="zh"
        initialTab="output"
        onConfirmOutput={onConfirmAfterEmpty}
      />,
    )
    await waitFor(() => {
      expect(screen.getByRole('alert').textContent).toContain('当前项目不存在或尚未初始化')
    })
    expect(screen.queryByText('输出预检通过，可继续输出。')).toBeNull()
    expect(onConfirmAfterEmpty).not.toHaveBeenCalled()
  })
})
