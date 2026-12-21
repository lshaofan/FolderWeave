// @vitest-environment jsdom
import { act, cleanup, fireEvent, render, screen, waitFor, within } from '@testing-library/react'
import { afterEach, describe, expect, it, vi } from 'vitest'
import { invoke } from '@tauri-apps/api/core'
import fixture from '../../tests/snapshots-v1.json'
import { captureSnapshot, readSnapshots, verifySnapshot, type SnapshotEntry, type SnapshotsView } from './bridge/snapshots'
import { VersionsPage } from './VersionsPage'

vi.mock('@tauri-apps/api/core', () => ({ invoke: vi.fn() }))
const host = vi.mocked(invoke)
const uuidV4 = /^[0-9a-f]{8}-[0-9a-f]{4}-4[0-9a-f]{3}-[89ab][0-9a-f]{3}-[0-9a-f]{12}$/

const baseProps = {
  session: 'space',
  cursor: 'folder',
  language: 'zh' as const,
  onClose: vi.fn(),
  onBusy: vi.fn(),
  onDirty: vi.fn(),
  onChanged: vi.fn(),
  onExpired: vi.fn(),
}

const emptyVersions = {
  version: 1 as const,
  revision: 'project-and-files',
  canEdit: true,
  files: [
    { id: '11111111-1111-4111-8111-111111111111', path: ['设计', '方案-v1.txt'], available: true },
    { id: '22222222-2222-4222-8222-222222222222', path: ['送审', '方案副本.txt'], available: true },
    { id: '99999999-9999-4999-8999-999999999999', path: ['归档', '失联原件.txt'], available: false },
  ],
  groups: [],
  suggestions: [],
}

function captureCalls() {
  return host.mock.calls
    .filter(([name]) => name === 'snapshots_capture')
    .map(([, args]) => (args as { request: Record<string, unknown> }).request)
}

afterEach(() => {
  cleanup()
  vi.resetAllMocks()
})

describe('snapshots bridge contract (v1)', () => {
  it('matches tests/snapshots-v1.json for read, capture, and verify and rejects unsupported versions', async () => {
    host.mockImplementation(async command => {
      if (command === 'snapshots_read') return fixture.view
      if (command === 'snapshots_capture') return fixture.captureResult
      if (command === 'snapshots_verify') return fixture.verifyResult
      throw new Error(`unexpected command ${String(command)}`)
    })

    const view = await readSnapshots('space', 'folder')
    expect(view).toEqual(fixture.view)
    expect(host).toHaveBeenCalledWith('snapshots_read', { version: 1, session: 'space', cursor: 'folder' })

    const captured = await captureSnapshot('space', 'folder', {
      operationId: fixture.captureRequest.operationId,
      revision: fixture.captureRequest.revision,
      recordId: fixture.captureRequest.recordId,
      note: `  ${fixture.captureRequest.note}  `,
    })
    expect(captured).toEqual(fixture.captureResult)
    expect(host).toHaveBeenCalledWith('snapshots_capture', {
      session: 'space',
      cursor: 'folder',
      request: fixture.captureRequest,
    })

    const verified = await verifySnapshot('space', 'folder', fixture.verifyResult.snapshotId)
    expect(verified).toEqual(fixture.verifyResult)
    expect(host).toHaveBeenCalledWith('snapshots_verify', {
      version: 1,
      session: 'space',
      cursor: 'folder',
      snapshotId: fixture.verifyResult.snapshotId,
    })

    host.mockClear()
    await expect(captureSnapshot('space', 'folder', {
      operationId: fixture.captureRequest.operationId,
      revision: fixture.captureRequest.revision,
      recordId: fixture.captureRequest.recordId,
      note: '含控制字符\u0007',
    })).rejects.toEqual({ code: 'INVALID_NOTE' })
    expect(host).not.toHaveBeenCalled()

    host.mockResolvedValueOnce({ ...fixture.view, version: 2 })
    await expect(readSnapshots('space', 'folder')).rejects.toEqual({ code: 'UNSUPPORTED_VERSION' })

    host.mockResolvedValueOnce({ ...fixture.captureResult, version: 2 })
    await expect(captureSnapshot('space', 'folder', {
      operationId: fixture.captureRequest.operationId,
      revision: fixture.captureRequest.revision,
      recordId: fixture.captureRequest.recordId,
    })).rejects.toEqual({ code: 'UNSUPPORTED_VERSION' })

    host.mockResolvedValueOnce({ ...fixture.verifyResult, version: 2 })
    await expect(verifySnapshot('space', 'folder', fixture.verifyResult.snapshotId)).rejects.toEqual({ code: 'UNSUPPORTED_VERSION' })
  })
})

describe('snapshots UI workflows', () => {
  it('captures two identical files with deduplication, displays summary, and sends only recordId and UUID v4 operationId', async () => {
    const firstSnap = fixture.view.snapshots[0]! as SnapshotEntry
    const secondSnap = fixture.captureResult.snapshot as SnapshotEntry
    let snapshotsState: SnapshotsView = {
      version: 1,
      revision: 'rev-1',
      canCapture: true,
      summary: {
        totalSnapshots: 0,
        protectedSnapshots: 0,
        uniqueBlobs: 0,
        logicalBytes: 0,
        dedupBytes: 0,
        savedBytes: 0,
        autoEnabled: false,
      },
      files: [
        { id: firstSnap.recordId, path: firstSnap.path, available: true, size: 1024, snapshotCount: 0 },
        { id: secondSnap.recordId, path: secondSnap.path, available: true, size: 1024, snapshotCount: 0 },
        { id: '99999999-9999-4999-8999-999999999999', path: ['归档', '失联原件.txt'], available: false, size: 512, snapshotCount: 0 },
      ],
      snapshots: [],
    }
    let step = 0
    host.mockImplementation(async command => {
      if (command === 'versions_read') return { ...emptyVersions, revision: snapshotsState.revision }
      if (command === 'snapshots_read') return snapshotsState
      if (command === 'snapshots_capture') {
        step++
        if (step === 1) {
          const summary = {
            totalSnapshots: 1,
            protectedSnapshots: 1,
            uniqueBlobs: 1,
            logicalBytes: 1024,
            dedupBytes: 1024,
            savedBytes: 0,
            autoEnabled: false,
          }
          snapshotsState = {
            ...snapshotsState,
            revision: 'rev-2',
            summary,
            files: snapshotsState.files.map(file => file.id === firstSnap.recordId ? { ...file, snapshotCount: 1 } : file),
            snapshots: [firstSnap],
          }
          return { version: 1, snapshot: firstSnap, reusedBlob: false, replayed: false, summary }
        }
        const summary = fixture.captureResult.summary
        snapshotsState = {
          ...snapshotsState,
          revision: 'rev-3',
          summary,
          files: snapshotsState.files.map(file => file.id === secondSnap.recordId ? { ...file, snapshotCount: 1 } : file),
          snapshots: [firstSnap, secondSnap],
        }
        return fixture.captureResult
      }
      throw new Error(`unexpected ${String(command)}`)
    })

    render(<VersionsPage {...baseProps}/>)
    const section = await screen.findByRole('region', { name: '内容快照' })
    expect(within(section).getByText('自动快照已关闭')).toBeTruthy()
    expect(within(section).getByText('暂无快照记录')).toBeTruthy()

    // First capture (new content blob)
    fireEvent.click(within(section).getByRole('button', { name: '捕获快照' }))
    expect(screen.queryByRole('radio', { name: /失联原件/ })).toBeNull()
    fireEvent.click(screen.getByRole('radio', { name: /方案-v1\.txt/ }))
    fireEvent.change(screen.getByLabelText('快照备注（可选）'), { target: { value: '定稿前留底' } })
    fireEvent.click(screen.getByRole('button', { name: '确认捕获快照' }))
    expect(await screen.findByText('已捕获受保护快照')).toBeTruthy()

    // Second capture (reuses deduplicated blob)
    const updatedSection = await screen.findByRole('region', { name: '内容快照' })
    fireEvent.click(within(updatedSection).getByRole('button', { name: '捕获快照' }))
    fireEvent.click(screen.getByRole('radio', { name: /方案副本\.txt/ }))
    fireEvent.change(screen.getByLabelText('快照备注（可选）'), { target: { value: '同内容复核' } })
    fireEvent.click(screen.getByRole('button', { name: '确认捕获快照' }))
    expect(await screen.findByText('已捕获快照，已复用同内容正文')).toBeTruthy()

    const finalSection = await screen.findByRole('region', { name: '内容快照' })
    expect(within(finalSection).getByText('去重后占用 1 KB')).toBeTruthy()
    expect(within(finalSection).getByText('共 2 条受保护快照（1 份正文）')).toBeTruthy()
    expect(within(finalSection).getByText('已节省 1 KB')).toBeTruthy()
    expect(within(finalSection).getByText('自动快照已关闭')).toBeTruthy()
    expect(within(finalSection).getAllByText('手动 · 受保护')).toHaveLength(2)
    expect(within(finalSection).getAllByTitle(firstSnap.sha256)).toHaveLength(2)

    // Verify reverse chronological order (secondSnap capturedAtMs > firstSnap capturedAtMs)
    const items = within(finalSection).getAllByRole('listitem')
    expect(items[0]!.textContent).toContain('方案副本.txt')
    expect(items[1]!.textContent).toContain('方案-v1.txt')

    // Verify request contract: only version, operationId (UUID v4), revision, recordId, note — no paths or content
    const requests = captureCalls()
    expect(requests).toHaveLength(2)
    expect(requests[0]).toEqual({
      version: 1,
      operationId: expect.stringMatching(uuidV4),
      revision: 'rev-1',
      recordId: firstSnap.recordId,
      note: '定稿前留底',
    })
    expect(requests[1]).toEqual({
      version: 1,
      operationId: expect.stringMatching(uuidV4),
      revision: 'rev-2',
      recordId: secondSnap.recordId,
      note: '同内容复核',
    })
    expect(requests[0]!.operationId).not.toBe(requests[1]!.operationId)
    expect(Object.keys(requests[0]!).sort()).toEqual(['note', 'operationId', 'recordId', 'revision', 'version'])
    expect(baseProps.onChanged).toHaveBeenCalledTimes(2)
  })

  it('verifies snapshot integrity for both intact and corrupted results and isolates read failures', async () => {
    const view: SnapshotsView = {
      ...(fixture.view as SnapshotsView),
      snapshots: [
        fixture.view.snapshots[0] as SnapshotsView['snapshots'][number],
        fixture.captureResult.snapshot as SnapshotsView['snapshots'][number],
      ],
    }
    host.mockImplementation(async (command, args) => {
      if (command === 'versions_read') return emptyVersions
      if (command === 'snapshots_read') return view
      if (command === 'snapshots_verify') {
        const snapshotId = (args as { snapshotId: string }).snapshotId
        return {
          version: 1,
          snapshotId,
          sha256: fixture.verifyResult.sha256,
          size: 1024,
          verified: snapshotId === fixture.view.snapshots[0]!.id,
        }
      }
      throw new Error(`unexpected ${String(command)}`)
    })

    render(<VersionsPage {...baseProps}/>)
    const section = await screen.findByRole('region', { name: '内容快照' })
    const items = within(section).getAllByRole('listitem')
    // Reverse order: items[0] is captureResult.snapshot (will fail), items[1] is view.snapshots[0] (will pass)
    fireEvent.click(within(items[1]!).getByRole('button', { name: '核验完整性' }))
    expect(await within(items[1]!).findByText('内容完整')).toBeTruthy()

    fireEvent.click(within(items[0]!).getByRole('button', { name: '核验完整性' }))
    const failBadge = await within(items[0]!).findByRole('alert')
    expect(failBadge.textContent).toBe('内容校验失败')

    // Error isolation: snapshots_read fails while versions_read still renders groups
    cleanup()
    host.mockImplementation(async command => {
      if (command === 'versions_read') {
        return {
          ...emptyVersions,
          groups: [{ id: 'g1', name: '设计定稿组', members: [emptyVersions.files[0]!.id, emptyVersions.files[1]!.id], finalId: null, history: [] }],
        }
      }
      if (command === 'snapshots_read') throw { code: 'IO_ERROR' }
    })
    render(<VersionsPage {...baseProps}/>)
    expect(await screen.findByRole('button', { name: '设计定稿组' })).toBeTruthy()
    expect((await screen.findByRole('alert')).textContent).toContain('无法读取快照记录')
  })

  it('preselects a version group member for snapshot capture, hides capture on missing members, and displays group snapshot history', async () => {
    const availId = '11111111-1111-4111-8111-111111111111'
    const missingId = '99999999-9999-4999-8999-999999999999'
    const groupVersions = {
      ...emptyVersions,
      groups: [
        {
          id: 'g-1',
          name: '方案版本组',
          members: [availId, missingId],
          finalId: availId,
          history: [{ from: null, to: availId, atMs: 1767225500000 }],
        },
      ],
    }
    const snapshotsState: SnapshotsView = {
      version: 1,
      revision: 'rev-g',
      canCapture: true,
      summary: {
        totalSnapshots: 2,
        protectedSnapshots: 2,
        uniqueBlobs: 2,
        logicalBytes: 1536,
        dedupBytes: 1536,
        savedBytes: 0,
        autoEnabled: false,
      },
      files: [
        { id: availId, path: ['设计', '方案-v1.txt'], available: true, size: 1024, snapshotCount: 1 },
        { id: missingId, path: ['归档', '失联原件.txt'], available: false, size: 512, snapshotCount: 1 },
      ],
      snapshots: [
        {
          id: 'snap-missing',
          recordId: missingId,
          path: ['归档', '失联原件.txt'],
          currentPath: null,
          available: false,
          sha256: 'bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb',
          size: 512,
          capturedAtMs: 1767225550000,
          trigger: 'manual',
          protected: true,
          note: '失联前备份',
        },
        {
          id: 'snap-moved',
          recordId: availId,
          path: ['草稿', '方案-v1.txt'],
          currentPath: ['设计', '方案-v1.txt'],
          available: true,
          sha256: 'aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa',
          size: 1024,
          capturedAtMs: 1767225600000,
          trigger: 'manual',
          protected: true,
        },
      ],
    }

    host.mockImplementation(async command => {
      if (command === 'versions_read') return groupVersions
      if (command === 'snapshots_read') return snapshotsState
      if (command === 'snapshots_capture') return {
        version: 1,
        snapshot: { ...snapshotsState.snapshots[1]!, id: 'snap-new', note: '从版本组捕获' },
        reusedBlob: true,
        replayed: false,
        summary: snapshotsState.summary,
      }
      throw new Error(`unexpected ${String(command)}`)
    })

    render(<VersionsPage {...baseProps}/>)
    fireEvent.click(await screen.findByRole('button', { name: '方案版本组' }))

    const members = within(screen.getByRole('region', { name: '版本成员' }))
    const availableRow = members.getByText('方案-v1.txt').closest('li')!
    const missingRow = members.getByText('失联原件.txt').closest('li')!
    expect(within(availableRow).getByRole('button', { name: '捕获快照' })).toBeTruthy()
    expect(within(missingRow).queryByRole('button', { name: '捕获快照' })).toBeNull()

    const groupSnapshots = within(screen.getByRole('region', { name: '本组快照' }))
    expect(groupSnapshots.getByText('原件失联')).toBeTruthy()
    expect(groupSnapshots.getByText('当前路径：设计 / 方案-v1.txt')).toBeTruthy()

    // Clicking capture on the member opens the form preselected without writing immediately
    fireEvent.click(within(availableRow).getByRole('button', { name: '捕获快照' }))
    expect(captureCalls()).toHaveLength(0)
    const preselectedRadio = screen.getByRole('radio', { name: /方案-v1\.txt/ }) as HTMLInputElement
    expect(preselectedRadio.checked).toBe(true)

    fireEvent.change(screen.getByLabelText('快照备注（可选）'), { target: { value: '从版本组捕获' } })
    fireEvent.click(screen.getByRole('button', { name: '确认捕获快照' }))
    expect(await screen.findByText('已捕获快照，已复用同内容正文')).toBeTruthy()
    expect(captureCalls()).toEqual([
      expect.objectContaining({
        version: 1,
        operationId: expect.stringMatching(uuidV4),
        revision: 'rev-g',
        recordId: availId,
        note: '从版本组捕获',
      }),
    ])
  })

  it('handles INSUFFICIENT_SPACE, SNAPSHOT_LIMIT, IDENTITY_CHANGED, and OP_CONFLICT accurately', async () => {
    let errorToThrow: { code: string } | undefined = { code: 'INSUFFICIENT_SPACE' }
    host.mockImplementation(async command => {
      if (command === 'versions_read') return emptyVersions
      if (command === 'snapshots_read') return fixture.view
      if (command === 'snapshots_capture') {
        if (errorToThrow) throw errorToThrow
        return fixture.captureResult
      }
      throw new Error(`unexpected ${String(command)}`)
    })

    render(<VersionsPage {...baseProps}/>)
    fireEvent.click(within(await screen.findByRole('region', { name: '内容快照' })).getByRole('button', { name: '捕获快照' }))
    fireEvent.click(screen.getByRole('radio', { name: /方案副本\.txt/ }))
    fireEvent.change(screen.getByLabelText('快照备注（可选）'), { target: { value: '保留输入测试' } })

    // 1. INSUFFICIENT_SPACE keeps form & input
    fireEvent.click(screen.getByRole('button', { name: '确认捕获快照' }))
    expect((await screen.findByRole('alert')).textContent).toContain('磁盘空间不足')
    expect((screen.getByLabelText('快照备注（可选）') as HTMLInputElement).value).toBe('保留输入测试')
    expect((screen.getByRole('radio', { name: /方案副本\.txt/ }) as HTMLInputElement).checked).toBe(true)

    // 2. SNAPSHOT_LIMIT and CATALOG_LIMIT both map to limit message and keep form & input
    errorToThrow = { code: 'SNAPSHOT_LIMIT' }
    fireEvent.click(screen.getByRole('button', { name: '确认捕获快照' }))
    expect((await screen.findByRole('alert')).textContent).toContain('200 MB')
    expect((screen.getByLabelText('快照备注（可选）') as HTMLInputElement).value).toBe('保留输入测试')

    errorToThrow = { code: 'CATALOG_LIMIT' }
    fireEvent.click(screen.getByRole('button', { name: '确认捕获快照' }))
    expect((await screen.findByRole('alert')).textContent).toContain('200 MB')
    expect((screen.getByLabelText('快照备注（可选）') as HTMLInputElement).value).toBe('保留输入测试')

    // 3. IDENTITY_CHANGED clears form, prompts refresh, and hands focus to refresh button
    errorToThrow = { code: 'IDENTITY_CHANGED' }
    fireEvent.click(screen.getByRole('button', { name: '确认捕获快照' }))
    expect((await screen.findByRole('alert')).textContent).toContain('原件或项目已变化')
    expect(screen.queryByRole('button', { name: '确认捕获快照' })).toBeNull()
    await waitFor(() => expect(document.activeElement).toBe(screen.getByRole('button', { name: '刷新版本组' })))

    // Refresh, open capture again, trigger OP_CONFLICT
    errorToThrow = { code: 'OP_CONFLICT' }
    fireEvent.click(screen.getByRole('button', { name: '刷新版本组' }))
    fireEvent.click(within(await screen.findByRole('region', { name: '内容快照' })).getByRole('button', { name: '捕获快照' }))
    fireEvent.click(screen.getByRole('radio', { name: /方案副本\.txt/ }))
    fireEvent.click(screen.getByRole('button', { name: '确认捕获快照' }))
    expect((await screen.findByRole('alert')).textContent).toContain('操作编号冲突')
    expect(screen.queryByRole('button', { name: '确认捕获快照' })).toBeNull()

    // Refresh and succeed with a new UUID v4 operationId
    errorToThrow = undefined
    fireEvent.click(screen.getByRole('button', { name: '刷新版本组' }))
    fireEvent.click(within(await screen.findByRole('region', { name: '内容快照' })).getByRole('button', { name: '捕获快照' }))
    fireEvent.click(screen.getByRole('radio', { name: /方案副本\.txt/ }))
    fireEvent.click(screen.getByRole('button', { name: '确认捕获快照' }))
    expect(await screen.findByText('已捕获快照，已复用同内容正文')).toBeTruthy()
    const calls = captureCalls()
    expect(calls[calls.length - 1]!.operationId).not.toBe(calls[calls.length - 2]!.operationId)
  })

  it('supports read-only inspection and verification, blocks IME composition submission, invalidates on cross-window change, and renders English UI', async () => {
    // 1. Read-only mode in English: cannot capture, still views history & verifies integrity
    host.mockImplementation(async command => {
      if (command === 'versions_read') return { ...emptyVersions, canEdit: false }
      if (command === 'snapshots_read') return { ...fixture.view, canCapture: false }
      if (command === 'snapshots_verify') return fixture.verifyResult
      throw new Error(`unexpected ${String(command)}`)
    })
    render(<VersionsPage {...baseProps} language="en"/>)
    const enSection = await screen.findByRole('region', { name: 'Content snapshots' })
    expect(within(enSection).queryByRole('button', { name: 'Capture snapshot' })).toBeNull()
    expect(within(enSection).getByText(/Read-only mode/)).toBeTruthy()
    expect(within(enSection).getByText('Deduplicated 1 KB')).toBeTruthy()
    expect(within(enSection).getByText('2 protected snapshots (1 content blob)')).toBeTruthy()
    expect(within(enSection).getByText('Saved 1 KB')).toBeTruthy()
    expect(within(enSection).getByText('Auto snapshots off')).toBeTruthy()
    fireEvent.click(within(enSection).getByRole('button', { name: 'Verify integrity' }))
    expect(await within(enSection).findByText('Content intact')).toBeTruthy()

    // 2. IME composition & note length validation
    cleanup()
    host.mockImplementation(async command => {
      if (command === 'versions_read') return emptyVersions
      if (command === 'snapshots_read') return fixture.view
      if (command === 'snapshots_capture') return fixture.captureResult
      throw new Error(`unexpected ${String(command)}`)
    })
    render(<VersionsPage {...baseProps}/>)
    fireEvent.click(within(await screen.findByRole('region', { name: '内容快照' })).getByRole('button', { name: '捕获快照' }))
    fireEvent.click(screen.getByRole('radio', { name: /方案副本\.txt/ }))
    const noteInput = screen.getByLabelText('快照备注（可选）')
    fireEvent.change(noteInput, { target: { value: '长'.repeat(121) } })
    expect(noteInput.getAttribute('aria-invalid')).toBe('true')
    const describedBy = noteInput.getAttribute('aria-describedby')
    expect(describedBy).toBeTruthy()
    const noteError = document.getElementById(describedBy!)
    expect(noteError?.getAttribute('role')).toBe('alert')
    expect(noteError?.textContent).toContain('120')
    expect(screen.getByRole('button', { name: '确认捕获快照' }).matches(':disabled')).toBe(true)

    fireEvent.change(noteInput, { target: { value: '候选词' } })
    fireEvent.compositionStart(noteInput)
    const keyAllowed = fireEvent.keyDown(noteInput, { key: 'Enter' })
    fireEvent.submit(noteInput.closest('form')!)
    expect(keyAllowed).toBe(false)
    expect(captureCalls()).toHaveLength(0)

    fireEvent.compositionEnd(noteInput)
    fireEvent.submit(noteInput.closest('form')!)
    expect(await screen.findByText('已捕获快照，已复用同内容正文')).toBeTruthy()
    expect(captureCalls()).toHaveLength(1)

    // 3. Cross-window folderweave-change discards in-flight snapshots_read and invalidates view
    cleanup()
    let resolveInflight!: (value: unknown) => void
    const inflight = new Promise(resolve => { resolveInflight = resolve })
    host.mockImplementation(async command => {
      if (command === 'versions_read') return emptyVersions
      if (command === 'snapshots_read') return inflight
      throw new Error(`unexpected ${String(command)}`)
    })
    render(<VersionsPage {...baseProps} layoutKey="layout" tabId="self"/>)
    act(() => {
      window.dispatchEvent(new CustomEvent('folderweave-change', {
        detail: { kind: 'snapshots', layoutKey: 'layout', tabId: 'peer' },
      }))
    })
    await act(async () => resolveInflight(fixture.view))
    expect((await screen.findByRole('alert')).textContent).toContain('请刷新后重新选择')
    expect(screen.queryByRole('region', { name: '内容快照' })).toBeNull()
    await waitFor(() => expect(screen.getByRole('button', { name: '刷新版本组' }).matches(':disabled')).toBe(false))
  })

  it('handles STALE_SESSION, READ_ONLY, replayed capture without duplicate onChanged, and search/pagination in file picker', async () => {
    // 1. Replayed capture does not call onChanged; STALE_SESSION calls onExpired
    let mode: 'replay' | 'readonly' | 'expired' = 'replay'
    host.mockImplementation(async command => {
      if (command === 'versions_read') return emptyVersions
      if (command === 'snapshots_read') return fixture.view
      if (command === 'snapshots_capture') {
        if (mode === 'replay') return { ...fixture.captureResult, replayed: true }
        if (mode === 'readonly') throw { code: 'READ_ONLY' }
        throw { code: 'STALE_SESSION' }
      }
      throw new Error(`unexpected ${String(command)}`)
    })
    render(<VersionsPage {...baseProps}/>)
    fireEvent.click(within(await screen.findByRole('region', { name: '内容快照' })).getByRole('button', { name: '捕获快照' }))
    fireEvent.click(screen.getByRole('radio', { name: /方案副本\.txt/ }))
    fireEvent.click(screen.getByRole('button', { name: '确认捕获快照' }))
    expect(await screen.findByText('已捕获快照，已复用同内容正文')).toBeTruthy()
    expect(baseProps.onChanged).not.toHaveBeenCalled()

    // 2. READ_ONLY clears capture form and displays readonly alert
    mode = 'readonly'
    fireEvent.click(within(await screen.findByRole('region', { name: '内容快照' })).getByRole('button', { name: '捕获快照' }))
    fireEvent.click(screen.getByRole('radio', { name: /方案副本\.txt/ }))
    fireEvent.click(screen.getByRole('button', { name: '确认捕获快照' }))
    expect((await screen.findByRole('alert')).textContent).toContain('只读或已失去授权')

    // 3. STALE_SESSION calls onExpired
    mode = 'expired'
    fireEvent.click(screen.getByRole('button', { name: '刷新版本组' }))
    fireEvent.click(within(await screen.findByRole('region', { name: '内容快照' })).getByRole('button', { name: '捕获快照' }))
    fireEvent.click(screen.getByRole('radio', { name: /方案副本\.txt/ }))
    fireEvent.click(screen.getByRole('button', { name: '确认捕获快照' }))
    await waitFor(() => expect(baseProps.onExpired).toHaveBeenCalledOnce())

    // 4. Search & 100-per-page pagination in capture picker
    cleanup()
    const manyFiles = Array.from({ length: 105 }, (_, index) => ({
      id: `file-${index}`,
      path: ['目录', `图纸-${String(index + 1).padStart(3, '0')}.dwg`],
      available: true,
      size: 2048,
      snapshotCount: index % 3,
    }))
    host.mockImplementation(async command => {
      if (command === 'versions_read') return emptyVersions
      if (command === 'snapshots_read') return { ...fixture.view, files: manyFiles }
      throw new Error(`unexpected ${String(command)}`)
    })
    render(<VersionsPage {...baseProps}/>)
    fireEvent.click(within(await screen.findByRole('region', { name: '内容快照' })).getByRole('button', { name: '捕获快照' }))
    expect(screen.getByText('1 / 2')).toBeTruthy()
    expect(screen.getAllByRole('radio')).toHaveLength(100)
    fireEvent.click(screen.getByRole('button', { name: '下一页' }))
    expect(screen.getByText('2 / 2')).toBeTruthy()
    expect(screen.getAllByRole('radio')).toHaveLength(5)
    fireEvent.change(screen.getByRole('searchbox', { name: '查找文件' }), { target: { value: '图纸-105' } })
    expect(screen.getAllByRole('radio')).toHaveLength(1)
    expect(screen.getByRole('radio', { name: /图纸-105\.dwg/ })).toBeTruthy()
  })

  it('distinguishes verify STALE_REVISION/transient errors from corruption and unsticks verify after a failed write', async () => {
    const availId = '11111111-1111-4111-8111-111111111111'
    const otherId = '22222222-2222-4222-8222-222222222222'
    const groupVersions = {
      ...emptyVersions,
      groups: [{ id: 'g1', name: '报价组', members: [availId, otherId], finalId: null, history: [] }],
    }

    // 1. STALE_REVISION during verify prompts refresh, never reports content corruption
    let verifyBehavior: 'stale' | 'io' | 'deferred' = 'stale'
    let resolveDeferred!: (value: unknown) => void
    host.mockImplementation(async command => {
      if (command === 'versions_read') return groupVersions
      if (command === 'snapshots_read') return fixture.view
      if (command === 'versions_edit') throw { code: 'REJECTED' }
      if (command === 'snapshots_verify') {
        if (verifyBehavior === 'stale') throw { code: 'STALE_REVISION' }
        if (verifyBehavior === 'io') throw { code: 'IO_ERROR' }
        return new Promise(resolve => { resolveDeferred = resolve })
      }
      throw new Error(`unexpected ${String(command)}`)
    })

    render(<VersionsPage {...baseProps}/>)
    const section = await screen.findByRole('region', { name: '内容快照' })
    fireEvent.click(within(section).getByRole('button', { name: '核验完整性' }))
    expect((await within(section).findByRole('alert')).textContent).toContain('原件或项目已变化')
    expect(within(section).queryByText('内容校验失败')).toBeNull()

    // 2. Transient verify exception displays verifyFailed, never reports content corruption
    verifyBehavior = 'io'
    fireEvent.click(within(section).getByRole('button', { name: '核验完整性' }))
    expect(await within(section).findByText('无法完成核验，请刷新后重试。')).toBeTruthy()
    expect(within(section).queryByText('内容校验失败')).toBeNull()

    // 3. In-flight verify inside GroupDetails recovers after a failed version write
    fireEvent.click(screen.getByRole('button', { name: '报价组' }))
    const groupSnaps = await screen.findByRole('region', { name: '本组快照' })
    verifyBehavior = 'deferred'
    fireEvent.click(within(groupSnaps).getByRole('button', { name: '核验完整性' }))
    expect(within(groupSnaps).getByRole('button', { name: '正在核验…' }).matches(':disabled')).toBe(true)

    const members = within(screen.getByRole('region', { name: '版本成员' }))
    fireEvent.click(within(members.getByText('方案-v1.txt').closest('li')!).getByRole('button', { name: '设为定稿' }))
    expect(await screen.findByText(/无法保存/)).toBeTruthy()

    await act(async () => resolveDeferred(fixture.verifyResult))
    await waitFor(() => {
      const btn = within(groupSnaps).getByRole('button', { name: '核验完整性' })
      expect(btn.matches(':disabled')).toBe(false)
    })
    expect(within(groupSnaps).getByText('内容完整')).toBeTruthy()
  })

  it('handles nullable file sizes, zero available files, snapshots-based group eligibility, and versions-fail capture roundtrip', async () => {
    const availId = '11111111-1111-4111-8111-111111111111'
    const ineligibleId = '22222222-2222-4222-8222-222222222222'

    // 1. versions_read fails while snapshots_read succeeds: entering and backing out of capture never shows fake loading
    const nullableSizeView: SnapshotsView = {
      ...(fixture.view as SnapshotsView),
      files: [
        { id: availId, path: ['设计', '方案-v1.txt'], available: true, size: null, snapshotCount: 1 },
      ],
    }
    host.mockImplementation(async command => {
      if (command === 'versions_read') throw { code: 'IO_ERROR' }
      if (command === 'snapshots_read') return nullableSizeView
      throw new Error(`unexpected ${String(command)}`)
    })
    render(<VersionsPage {...baseProps}/>)
    expect((await screen.findByRole('alert')).textContent).toContain('无法读取版本组')
    const section = await screen.findByRole('region', { name: '内容快照' })
    fireEvent.click(within(section).getByRole('button', { name: '捕获快照' }))
    // size: null renders cleanly without fabricating "0 B"
    const radioLabel = screen.getByRole('radio', { name: /方案-v1\.txt/ }).closest('label')!
    expect(radioLabel.textContent).toContain('已有 1 条快照')
    expect(radioLabel.textContent).not.toContain('0 B')

    fireEvent.click(screen.getByRole('button', { name: '返回版本组' }))
    expect(await screen.findByText('无法读取版本组，请刷新。')).toBeTruthy()
    expect(screen.queryByText('正在读取版本组…')).toBeNull()

    // 2. Zero available files omits duplicate needsFile prompt; GroupDetails checks snapshotsView.files eligibility
    cleanup()
    host.mockImplementation(async command => {
      if (command === 'versions_read') {
        return {
          ...emptyVersions,
          groups: [{ id: 'g2', name: '筛选组', members: [availId, ineligibleId], finalId: null, history: [] }],
        }
      }
      if (command === 'snapshots_read') {
        return {
          ...(fixture.view as SnapshotsView),
          files: [
            { id: availId, path: ['设计', '方案-v1.txt'], available: false, size: null, snapshotCount: 0 },
          ],
        }
      }
      throw new Error(`unexpected ${String(command)}`)
    })
    render(<VersionsPage {...baseProps}/>)
    fireEvent.click(within(await screen.findByRole('region', { name: '内容快照' })).getByRole('button', { name: '捕获快照' }))
    expect(screen.getByText('没有可捕获的文件')).toBeTruthy()
    expect(screen.queryByText('请选择一个可用文件。')).toBeNull()

    fireEvent.click(screen.getByRole('button', { name: '返回版本组' }))
    fireEvent.click(screen.getByRole('button', { name: '筛选组' }))
    const members = within(screen.getByRole('region', { name: '版本成员' }))
    expect(members.queryByRole('button', { name: '捕获快照' })).toBeNull()
  })
})
