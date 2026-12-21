// @vitest-environment jsdom
import { act, cleanup, fireEvent, render, screen, waitFor, within } from '@testing-library/react'
import { afterEach, expect, it, vi } from 'vitest'
import { invoke } from '@tauri-apps/api/core'
import { VersionsPage } from './VersionsPage'

vi.mock('@tauri-apps/api/core', () => ({ invoke: vi.fn() }))
const host = vi.mocked(invoke)
const props = { session: 'space', cursor: 'folder', language: 'zh' as const,
  onClose: vi.fn(), onBusy: vi.fn(), onDirty: vi.fn(), onChanged: vi.fn(), onExpired: vi.fn() }
const documents = [
  { id: 'a', path: ['设计', '报价.docx'], available: true },
  { id: 'b', path: ['交付', '报价.pdf'], available: true },
  { id: 'c', path: ['报价.xlsx'], available: true },
  { id: 'missing', path: ['旧稿.pdf'], available: false },
]
const empty = { version: 1, revision: '11', canEdit: true, files: documents, groups: [], suggestions: [] }
const emptySnapshots = {
  version: 1,
  revision: '11',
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
  files: documents.map(doc => ({ ...doc, size: 1024, snapshotCount: 0 })),
  snapshots: [],
}
const uuidV4 = /^[0-9a-f]{8}-[0-9a-f]{4}-4[0-9a-f]{3}-[89ab][0-9a-f]{3}-[0-9a-f]{12}$/
function edits() {
  return host.mock.calls.filter(([name]) => name === 'versions_edit').map(([, args]) =>
    (args as { edit: { operationId: string } }).edit)
}

afterEach(() => { cleanup(); vi.resetAllMocks() })

it('creates a version group across folders and formats only after an explicit valid submission', async () => {
  let view: Record<string, unknown> = empty
  host.mockImplementation(async name => {
    if (name === 'versions_read') return view
    if (name === 'snapshots_read') return emptySnapshots
    view = { ...empty, revision: '12', groups: [
      { id: 'g', name: '客户报价', members: ['a', 'b'], finalId: null, history: [] },
    ] }
  })
  render(<VersionsPage {...props}/>)
  await screen.findByText('暂无版本组')
  fireEvent.click(screen.getByRole('button', { name: '新建版本组' }))
  fireEvent.change(screen.getByLabelText('版本组名称'), { target: { value: ' 客户报价 ' } })
  fireEvent.click(screen.getByRole('checkbox', { name: /报价\.docx/ }))
  expect(screen.queryByRole('checkbox', { name: /旧稿/ })).toBeNull()
  const save = screen.getByRole('button', { name: '创建版本组' })
  expect(save.matches(':disabled')).toBe(true)
  fireEvent.click(screen.getByRole('checkbox', { name: /报价\.pdf/ }))
  expect(host.mock.calls.some(([name]) => name === 'versions_edit')).toBe(false)
  fireEvent.click(save)
  expect(await screen.findByRole('button', { name: '客户报价' })).toBeTruthy()
  expect(host).toHaveBeenCalledWith('versions_edit', { session: 'space', cursor: 'folder',
    edit: { version: 1, revision: '11', operationId: expect.stringMatching(uuidV4),
      action: { op: 'create', name: '客户报价', members: ['a', 'b'] } } })
})

it('keeps a missing final selected, adds a member, changes final history, and never removes the final', async () => {
  let group = { id: 'g', name: '报价', members: ['a', 'missing'], finalId: 'missing' as string | null,
    history: [{ from: null, to: 'missing', atMs: 1700000000000 }] as { from: string | null; to: string | null; atMs: number }[] }
  let revision = 11
  host.mockImplementation(async (command, args) => {
    if (command === 'versions_read') return { ...empty, revision: String(revision), groups: [group] }
    if (command === 'snapshots_read') return { ...emptySnapshots, revision: String(revision) }
    const { action } = (args as { edit: { action: { op: string; members?: string[]; recordId: string | null } } }).edit
    const previous = group.finalId
    if (action.op === 'add') group = { ...group, members: [...group.members, ...action.members ?? []] }
    if (action.op === 'setFinal') group = { ...group, finalId: action.recordId,
      history: [...group.history, { from: previous, to: action.recordId, atMs: 1700000000000 + revision }] }
    if (action.op === 'remove') group = { ...group, members: group.members.filter(id => id !== action.recordId) }
    revision++
  })
  render(<VersionsPage {...props}/>)
  expect(await screen.findByText('定稿缺失')).toBeTruthy()
  fireEvent.click(screen.getByRole('button', { name: '报价' }))
  const members = within(screen.getByRole('region', { name: '版本成员' }))
  expect(members.getByText('定稿缺失')).toBeTruthy()
  expect(within(members.getByText('旧稿.pdf').closest('li')!).queryByRole('button', { name: '移出版本组' })).toBeNull()
  expect(host.mock.calls.some(([name]) => name === 'versions_edit')).toBe(false)
  fireEvent.click(screen.getByRole('button', { name: '追加成员' }))
  fireEvent.click(screen.getByRole('checkbox', { name: /报价\.pdf/ }))
  fireEvent.click(screen.getByRole('button', { name: '保存成员' }))
  const newMember = within(await screen.findByRole('region', { name: '版本成员' })).getByText('报价.pdf')
  fireEvent.click(within(newMember.closest('li')!).getByRole('button', { name: '设为定稿' }))
  const change = await screen.findByText('交付 / 报价.pdf')
  expect(within(change.closest('li')!).getByText('旧稿.pdf')).toBeTruthy()
  fireEvent.click(within(within(screen.getByRole('region', { name: '版本成员' })).getByText('旧稿.pdf').closest('li')!)
    .getByRole('button', { name: '移出版本组' }))
  const clear = await screen.findByRole('button', { name: '取消定稿' })
  fireEvent.click(clear)
  await waitFor(() => expect(within(screen.getByRole('region', { name: '定稿历史' })).getAllByText('未指定定稿')).toHaveLength(2))
  const operations = edits()
  expect(new Set(operations.map(operation => operation.operationId)).size).toBe(4)
  expect(operations).toEqual([
    { version: 1, revision: '11', action: { op: 'add', groupId: 'g', members: ['b'] } },
    { version: 1, revision: '12', action: { op: 'setFinal', groupId: 'g', recordId: 'b' } },
    { version: 1, revision: '13', action: { op: 'remove', groupId: 'g', recordId: 'missing' } },
    { version: 1, revision: '14', action: { op: 'setFinal', groupId: 'g', recordId: null } },
  ].map(operation => ({ ...operation, operationId: expect.stringMatching(uuidV4) })))
})

it('keeps Enter and a form submission from writing while IME input is being composed', async () => {
  host.mockImplementation(async command => {
    if (command === 'versions_read') return { ...empty, suggestions: [{ name: '报价建议', members: ['a', 'b'] }] }
    if (command === 'snapshots_read') return emptySnapshots
  })
  render(<VersionsPage {...props}/>)
  fireEvent.click(await screen.findByRole('button', { name: '核对建议' }))
  const name = screen.getByLabelText('版本组名称')
  fireEvent.compositionStart(name)
  const allowed = fireEvent.keyDown(name, { key: 'Enter' })
  fireEvent.submit(name.closest('form')!)
  expect(edits()).toHaveLength(0)
  expect(allowed).toBe(false)
  fireEvent.compositionEnd(name)
  fireEvent.change(name, { target: { value: '汇总报价' } })
  fireEvent.submit(name.closest('form')!)
  await screen.findByText('已保存版本组')
  expect(edits()).toEqual([expect.objectContaining({ operationId: expect.stringMatching(uuidV4),
    action: { op: 'create', name: '汇总报价', members: ['a', 'b'] } })])
})

it('opens a suggestion as a draft and rejects an outdated revision without replaying it', async () => {
  let revision = '11'
  let conflict = true
  host.mockImplementation(async command => {
    if (command === 'versions_read') return { ...empty, revision, suggestions: [{ name: '报价建议', members: ['a', 'b'] }] }
    if (command === 'snapshots_read') return { ...emptySnapshots, revision }
    if (conflict) { conflict = false; revision = '12'; throw { code: 'STORAGE_CHANGED' } }
  })
  render(<VersionsPage {...props}/>)
  fireEvent.click(await screen.findByRole('button', { name: '核对建议' }))
  expect(screen.getByDisplayValue('报价建议')).toBeTruthy()
  expect(screen.getAllByRole('checkbox', { checked: true })).toHaveLength(2)
  expect(host.mock.calls.some(([name]) => name === 'versions_edit')).toBe(false)
  fireEvent.click(screen.getByRole('button', { name: '创建版本组' }))
  expect((await screen.findByRole('alert')).textContent).toContain('请刷新后重新选择')
  expect(screen.queryByRole('button', { name: '创建版本组' })).toBeNull()
  fireEvent.click(screen.getByRole('button', { name: '刷新版本组' }))
  await screen.findByRole('button', { name: '核对建议' })
  expect(host.mock.calls.filter(([name]) => name === 'versions_edit')).toHaveLength(1)
})

it('invalidates an operation ID conflict and generates a fresh ID only after an explicit new choice', async () => {
  let revision = '11'
  let conflict = true
  host.mockImplementation(async command => {
    if (command === 'versions_read') return { ...empty, revision, suggestions: [{ name: '报价建议', members: ['a', 'b'] }] }
    if (command === 'snapshots_read') return { ...emptySnapshots, revision }
    if (conflict) { conflict = false; revision = '12'; throw { code: 'OP_CONFLICT' } }
  })
  render(<VersionsPage {...props}/>)
  fireEvent.click(await screen.findByRole('button', { name: '核对建议' }))
  fireEvent.click(screen.getByRole('button', { name: '创建版本组' }))
  expect((await screen.findByRole('alert')).textContent).toContain('操作编号冲突')
  expect(screen.queryByRole('button', { name: '创建版本组' })).toBeNull()
  fireEvent.click(screen.getByRole('button', { name: '刷新版本组' }))
  await screen.findByRole('button', { name: '核对建议' })
  expect(edits()).toHaveLength(1)
  fireEvent.click(screen.getByRole('button', { name: '核对建议' }))
  fireEvent.click(screen.getByRole('button', { name: '创建版本组' }))
  await screen.findByText('已保存版本组')
  expect(edits()).toHaveLength(2)
  expect(edits().map(operation => operation.operationId)).toEqual([
    expect.stringMatching(uuidV4), expect.stringMatching(uuidV4),
  ])
  expect(edits()[0]!.operationId).not.toBe(edits()[1]!.operationId)
})

it('disregards an in-flight read from before a project change and permits a fresh read-only view', async () => {
  let resolveOld!: (view: unknown) => void
  const before = new Promise(resolve => { resolveOld = resolve })
  let firstVersions = true
  let firstSnapshots = true
  host.mockImplementation(async command => {
    if (command === 'versions_read') {
      if (firstVersions) { firstVersions = false; return before }
      return { ...empty, revision: '12', canEdit: false }
    }
    if (command === 'snapshots_read') {
      if (firstSnapshots) { firstSnapshots = false; return new Promise(() => {}) }
      return { ...emptySnapshots, revision: '12', canCapture: false }
    }
  })
  render(<VersionsPage {...props} layoutKey="layout" tabId="self" language="en"/>)
  act(() => { window.dispatchEvent(new CustomEvent('folderweave-change', {
    detail: { kind: 'project', layoutKey: 'layout', tabId: 'peer' },
  })) })
  await act(async () => resolveOld(empty))
  expect((await screen.findByRole('alert')).textContent).toContain('Refresh and review')
  expect(screen.queryByRole('button', { name: 'New version group' })).toBeNull()
  fireEvent.click(screen.getByRole('button', { name: 'Refresh version groups' }))
  expect(await screen.findByText('Version groups are read only.')).toBeTruthy()
  expect(screen.queryByRole('button', { name: 'New version group' })).toBeNull()
  expect(host.mock.calls.filter(([name]) => name === 'versions_edit')).toHaveLength(0)
})
