// @vitest-environment jsdom
import { act, cleanup, fireEvent, render, screen, within } from '@testing-library/react'
import { afterEach, expect, it, vi } from 'vitest'
import type { HubState } from '../../bridge/hub'
import { handoffLimit, readHandoffFile, type HandoffEntry } from '../../bridge/hubHandoff'
import { HubShell } from '../HubShell'
import { change, click, fixture, send } from '../canvasFixture'

vi.mock('@tauri-apps/api/core', () => ({ invoke: vi.fn() }))
afterEach(() => { cleanup(); send.mockReset(); vi.unstubAllGlobals() })

const commands = {
  preview: 'hub_handoff_preview', export: 'hub_handoff_export', history: 'hub_handoff_history',
  receive: 'hub_handoff_import_preview', apply: 'hub_handoff_apply', attachment: 'hub_handoff_attachment_export', receipt: 'hub_handoff_receipt_preview',
  abandon: 'hub_handoff_abandon',
}
const calls = (command: string) => send.mock.calls.filter(([name]) => name === command).map(([, args]) => args)
const approvedFile = { id: 'safe-file', name: '复核图纸.txt', size: 12, sha256: 'a'.repeat(64) }
const reviewedTask = { key: 'row-task', kind: 'task', title: '送审校核', change: 'added', localTitle: null,
  localProjectId: null, localAssigneeId: null, localTaskId: null,
  dueDate: '2027-05-04', role: '复核', detail: 'task · medium · 0%', attachments: [approvedFile] }
const packagePreview = { previewId: 'send-proof', packageId: 'package-1', kind: 'full', basePackageId: null, receiptFor: null,
  items: [reviewedTask], warnings: ['NOT_AUTHENTICATED', 'CHECK_ATTACHMENTS'], canApply: true, alreadyImported: false,
  recoverExport: false, suggestedName: '交接包.fwhandoff' }
const entry = (fields: Partial<HandoffEntry>): HandoffEntry => ({ pending: false, rolledBack: false, packageId: 'package-1',
  kind: 'full', direction: 'sent', basePackageId: null, receiptFor: null, createdAt: 1780000000000, items: [], ...fields })

function setup() {
  fixture()
  const prior = send.getMockImplementation()!
  const options = { revision: 1, saveError: '', receiveError: '', entries: [] as HandoffEntry[], received: false,
    recovery: false, duplicateTasks: false, mappedDelta: false, sourceProjectLink: '', requireNewDestination: false,
    receiveReceipt: false }
  const snapshot = async () => {
    const state = structuredClone(await prior('hub_state_read', {})) as HubState
    state.revision = options.revision
    state.contacts = [{ id: 'c1', name: '甲', org: '一所', tags: [] }]
    const task = { id: 'todo-a', title: '校核图纸', kind: 'task' as const, progress: 0, completed: false, completedAt: null,
        projectId: 'p', dueDate: '2027-05-03', priority: 'medium', sourceNoteId: null, subtasks: [], tags: [], createdAt: 10, updatedAt: 10,
        attachments: [{ spaceId: 's', projectId: 'p', folderId: 'f1', stableId: 'obj-f1', kind: 'file' as const }] }
    state.todos = [task as HubState['todos'][number]]
    if (options.duplicateTasks) {
      state.projects.push({ ...state.projects[0]!, id: 'p-other', name: '复核项目乙', folders: [] })
      state.todos.push({ ...state.todos[0]!, id: 'todo-b', projectId: 'p-other', attachments: [] })
    }
    if (options.received) state.todos.push({ ...state.todos[0]!, id: 'todo-local-review', title: '送审校核（接收副本）', attachments: [] })
    return state
  }
  send.mockImplementation(async (command, args) => {
    if (command === 'hub_state_read') return snapshot()
    if (command === commands.history) return { entries: options.entries }
    if (command === commands.preview) {
      const { query } = args as { query: { basePackageId?: string; tasks: { todoId: string }[] } }
      if (options.duplicateTasks) return { ...packagePreview, items: query.tasks.map(task => ({ ...reviewedTask,
        key: 'wire-' + task.todoId, title: '校核图纸', localTaskId: task.todoId, localProjectId: task.todoId === 'todo-a' ? 'p' : 'p-other', attachments: [] })) }
      return query.basePackageId ? { ...packagePreview, kind: 'delta', basePackageId: query.basePackageId, warnings: ['LOCAL_ITEMS_RETAINED'], items: [
        { ...reviewedTask, title: '', change: 'removed', attachments: [], dueDate: null, role: null, detail: '' },
      ] } : packagePreview
    }
    if (command === commands.receive) {
      if (options.receiveError) throw { code: options.receiveError }
      const { query } = args as { query: { projectId?: string; roleMappings?: Record<string, string> } }
      if (options.recovery) return { ...packagePreview, previewId: 'recover-proof', recoverExport: true, items: [] }
      if (options.receiveReceipt) return { ...packagePreview, previewId: 'receipt-in', kind: 'receipt', receiptFor: 'sent', items: [] }
      if (options.requireNewDestination) {
        if (!query.projectId) throw { code: 'HANDOFF_BASE_MISMATCH' }
        return { ...packagePreview, kind: 'delta', basePackageId: 'baseline',
          previewId: `receive-${calls(commands.receive).length}`,
          items: [{ ...reviewedTask, change: 'conflict', localProjectId: query.projectId }] }
      }
      if (options.sourceProjectLink) {
        const scenario = options.sourceProjectLink
        const project = { ...reviewedTask, key: 'project-first01', kind: 'project', title: '同名团队项目', role: null, attachments: [] }
        return { ...packagePreview, kind: 'delta', basePackageId: 'baseline', items: [
          { ...project, change: scenario === 'removed' ? 'removed' : 'conflict' },
          { ...project, key: 'project-second2', change: 'added' },
          { ...reviewedTask, sourceProjectKey: scenario === 'missing' ? 'missing-project' : scenario === 'not-task-project' ? 'older-task' : project.key,
            localProjectId: scenario === 'mapped-too' ? 'p' : null, change: 'conflict', localTaskId: 'todo-a' },
          { ...reviewedTask, key: 'older-task', title: '既有受影响任务', change: 'conflict', sourceProjectKey: project.key },
        ] }
      }
      if (options.mappedDelta) return { ...packagePreview, kind: 'delta', basePackageId: 'baseline', items: [
        { ...reviewedTask, change: 'changed', localProjectId: 'p', localAssigneeId: 'c1' },
        ...['old-one', 'old-two'].map(key => ({ ...reviewedTask, key, change: 'removed', title: '', detail: '', role: null, attachments: [] })),
      ] }
      return { ...packagePreview, previewId: `receive-${calls(commands.receive).length}`, alreadyImported: options.received,
        items: [{ ...reviewedTask, change: 'conflict', localTitle: '本机待办' }],
        warnings: query.roleMappings?.['复核'] ? ['NOT_AUTHENTICATED'] : ['NOT_AUTHENTICATED', 'UNMAPPED_ROLES'] }
    }
    if (command === commands.apply) {
      if (options.recovery) {
        options.revision++
        options.entries = options.entries.map(item => ({ ...item, pending: false }))
        return { state: await snapshot(), packageId: 'package-1', alreadyImported: false }
      }
      options.received = true
      options.revision++
      options.entries = [entry({ direction: 'received', items: [
          { key: 'row-task', kind: 'task', localId: 'todo-local-review', title: '送审校核（接收副本）', attachments: [approvedFile] },
        ] })]
      return { state: await snapshot(), packageId: 'package-1', alreadyImported: false }
    }
    if (command === commands.abandon) {
      const { input } = args as { input: { packageId: string } }
      options.entries = options.entries.filter(item => item.packageId !== input.packageId)
      options.revision++
      return snapshot()
    }
    if (command === commands.attachment) {
      options.revision++
      return { saved: true, fileName: '核对副本.txt', packageId: 'package-1' }
    }
    if (command === commands.receipt) return { ...packagePreview, previewId: 'receipt-proof', packageId: 'receipt-1', kind: 'receipt',
      receiptFor: 'package-1', items: [] }
    if (command === commands.export) {
      if (options.saveError) throw { code: options.saveError }
      options.revision++
      const receipt = (args as { input: { previewId: string } }).input.previewId === 'receipt-proof'
      return { saved: true, fileName: receipt ? '回执包.fwhandoff' : '交接包.fwhandoff', packageId: receipt ? 'receipt-1' : 'package-1' }
    }
    return prior(command, args)
  })
  async function open() {
    render(<HubShell host={{ protocol: 1, version: 'test', capabilities: ['hub'] }}
      workspace={{ session: 'session', activeId: 's', mode: 'organize', spaces: [{ id: 's', name: 's' }] }}
      language="zh" restoreFocus={false} themePrefs={{ activeTheme: 'su_bai', followSystem: false, density: 'comfortable',
        highContrast: false, reducedMotion: false, installedThemeName: null }}
      onThemeChange={vi.fn()} onWorkspaceChange={vi.fn()} onToggleLanguage={vi.fn()} onExpired={vi.fn()}
      onOpenFolderPage={vi.fn()} onOpenLegacySuite={vi.fn()} onOpenSpaceFile={vi.fn()} />)
    await screen.findAllByTitle('档案项目')
    fireEvent.click(screen.getAllByRole('button', { name: /^待办/ })[0]!)
    click('离线交接')
    return within(screen.getByRole('region', { name: '离线交接' }))
  }
  return { open, options }
}

it('待核发送从历史重选原包，只确认补记台账，回退接收记录不能开回执', async () => {
  const { open, options } = setup()
  options.recovery = true
  options.entries = [entry({ pending: true }), entry({ packageId: 'rolledback-1', direction: 'received', rolledBack: true })]
  const page = await open()
  click('交接记录')
  expect(await page.findByText(/待核发送/)).toBeTruthy()
  expect(page.getByText(/接收已回退/)).toBeTruthy()
  expect(page.queryByRole('button', { name: '生成回执预览' })).toBeNull()
  click('核对原交接包')
  fireEvent.change(page.getByLabelText('选择 .fwhandoff 文件'), { target: { files: [new File(['{"version":1}'], '原包.fwhandoff')] } })
  await page.findByText('原包.fwhandoff')
  expect(page.queryByLabelText('本地目标项目（可选）')).toBeNull()
  click('核对已另存包')
  expect(await page.findByText(/只补记本机发送记录/)).toBeTruthy()
  expect(page.queryByRole('button', { name: '确认接收' })).toBeNull()
  expect(page.queryByLabelText(/人员映射|本地目标项目/)).toBeNull()
  click('确认补记发送记录')
  expect(await page.findByText('已补记发送记录。')).toBeTruthy()
  expect(calls(commands.apply)).toMatchObject([{ input: { previewId: 'recover-proof', keepBoth: false } }])
  expect(calls(commands.export)).toHaveLength(0)
})

it('本机原目标已删除时，首次预检失败后可为同一包改选，并只确认最后的预检票据', async () => {
  const { open, options } = setup()
  options.duplicateTasks = true
  options.requireNewDestination = true
  const page = await open()
  click('接收')
  fireEvent.change(page.getByLabelText('选择 .fwhandoff 文件'), {
    target: { files: [new File(['{"version":1}'], '改挂任务.fwhandoff')] },
  })
  await page.findByText('改挂任务.fwhandoff')
  click('预检接收包')
  await page.findByText(/基线不匹配/)
  expect(page.queryByRole('button', { name: '确认接收' })).toBeNull()
  change('本地目标项目（可选）', 'p')
  click('预检接收包')
  const confirm = await page.findByRole('button', { name: '确认接收' })
  expect(confirm).toBeTruthy()
  change('本地目标项目（可选）', 'p-other')
  expect(page.queryByRole('button', { name: '确认接收' })).toBeNull()
  click('预检接收包')
  fireEvent.click(await page.findByRole('checkbox', { name: '保留本地记录及接收副本' }))
  click('确认接收')
  await page.findByText('已接收交接包。')
  expect(calls(commands.receive)).toMatchObject([
    { query: { text: '{"version":1}', expectedRevision: 1 } },
    { query: { projectId: 'p', expectedRevision: 1 } },
    { query: { projectId: 'p-other', expectedRevision: 1 } },
  ])
  expect(calls(commands.receive)[0]).not.toMatchObject({ query: { projectId: expect.any(String) } })
  expect(calls(commands.apply)).toMatchObject([{ input: { previewId: 'receive-3', keepBoth: true } }])
})

it('回执预检确认无任务后隐藏项目选择，后续预检不重用目标', async () => {
  const { open, options } = setup()
  options.receiveReceipt = true
  const page = await open()
  click('接收')
  fireEvent.change(page.getByLabelText('选择 .fwhandoff 文件'), {
    target: { files: [new File(['{"version":1}'], '收件回执.fwhandoff')] },
  })
  await page.findByLabelText('本地目标项目（可选）')
  click('预检接收包')
  await page.findByRole('button', { name: '确认接收' })
  expect(page.queryByLabelText('本地目标项目（可选）')).toBeNull()
  click('预检接收包')
  await page.findByRole('button', { name: '确认接收' })
  expect(calls(commands.receive)).toHaveLength(2)
  expect(calls(commands.receive)).not.toContainEqual(expect.objectContaining({ query: expect.objectContaining({ projectId: expect.any(String) }) }))
})

it('放弃待核记录需二次确认，取消可返回原记录', async () => {
  const { open, options } = setup()
  options.entries = [entry({ pending: true })]
  const page = await open()
  click('交接记录')
  fireEvent.click(await page.findByRole('button', { name: '放弃待核记录' }))
  expect(calls(commands.abandon)).toHaveLength(0)
  click('取消放弃')
  expect(page.queryByRole('button', { name: '确认放弃待核记录' })).toBeNull()
  click('放弃待核记录')
  click('确认放弃待核记录')
  expect(await page.findByText('已放弃待核记录。')).toBeTruthy()
  expect(calls(commands.abandon)).toMatchObject([{ input: { packageId: 'package-1' }, guard: { expectedRevision: 1 } }])
})

it('同名任务以本机项目与稳定编号区分，出包预览对应所选的同一任务', async () => {
  const { open, options } = setup()
  options.duplicateTasks = true
  const page = await open()
  expect(page.getByRole('checkbox', { name: /校核图纸 · 档案项目 · #todo-a/ })).toBeTruthy()
  fireEvent.click(page.getByRole('checkbox', { name: /校核图纸 · 复核项目乙 · #todo-b/ }))
  click('生成出包预览')
  const review = within(await page.findByRole('region', { name: '交接预览' }))
  expect(review.getByText('本机任务 · #todo-b')).toBeTruthy()
  expect(review.getByText('本机项目 · 复核项目乙')).toBeTruthy()
  expect(review.queryByText('本机任务 · #todo-a')).toBeNull()
  expect(calls(commands.preview)[0]).toMatchObject({ query: { tasks: [{ todoId: 'todo-b' }] } })
})

it('增量预览显示沿用的实际本机映射，并仅以短码区分无可公开标题的移出项', async () => {
  const { open, options } = setup()
  options.mappedDelta = true
  const page = await open()
  click('接收')
  fireEvent.change(page.getByLabelText('选择 .fwhandoff 文件'), { target: { files: [new File(['{"version":1}'], '增量.fwhandoff')] } })
  await page.findByText('增量.fwhandoff')
  click('预检接收包')
  const review = within(await page.findByRole('region', { name: '交接预览' }))
  expect(review.getByText('本机项目 · 档案项目')).toBeTruthy()
  expect(review.getByText('本机负责人 · 甲 · 一所')).toBeTruthy()
  expect(review.getByText('交接条目 · #old-one')).toBeTruthy()
  expect(review.getByText('交接条目 · #old-two')).toBeTruthy()
  expect(review.queryByText(/本地条目/)).toBeNull()
  expect(page.getAllByRole('option', { name: '沿用基线映射（如可用）' })).toHaveLength(2)
  expect(calls(commands.receive)[0]).toMatchObject({ query: { roleMappings: {} } })
})

it('待核原包与所选记录不一致时不开放补记确认', async () => {
  const { open, options } = setup()
  options.recovery = true
  options.entries = [entry({ packageId: 'different-package', pending: true })]
  const page = await open()
  click('交接记录')
  fireEvent.click(await page.findByRole('button', { name: '核对原交接包' }))
  fireEvent.change(page.getByLabelText('选择 .fwhandoff 文件'), { target: { files: [new File(['{"version":1}'], '另一包.fwhandoff')] } })
  await page.findByText('另一包.fwhandoff')
  click('核对已另存包')
  expect(await page.findByText(/文件与待核记录不匹配/)).toBeTruthy()
  expect(page.queryByRole('button', { name: '确认补记发送记录' })).toBeNull()
  expect(calls(commands.apply)).toHaveLength(0)
})

it('读取手选文件保留 UTF-8 BOM，由宿主确认是否为原包', async () => {
  const text = '\uFEFF{"version":1}'
  expect(await readHandoffFile(new File([text], '核对包.fwhandoff'))).toBe(text)
})

it('包内同名项目以行键区分并展示任务归属，受影响任务也单列冲突', async () => {
  const { open, options } = setup()
  options.sourceProjectLink = 'valid'
  const page = await open()
  click('接收')
  fireEvent.change(page.getByLabelText('选择 .fwhandoff 文件'), { target: { files: [new File(['{"version":1}'], '增量项目.fwhandoff')] } })
  await page.findByText('增量项目.fwhandoff')
  click('预检接收包')
  const review = within(await page.findByRole('region', { name: '交接预览' }))
  const affected = review.getByText('既有受影响任务').closest('li')!
  expect(within(affected).getByText('任务 · 冲突')).toBeTruthy()
  expect(within(affected).getByText('包内项目 · 同名团队项目 · #-first01')).toBeTruthy()
  const changed = review.getByText('送审校核').closest('li')!
  expect(within(changed).getByText('保留本机任务 · #todo-a')).toBeTruthy()
  expect(within(changed).getByText('包内项目 · 同名团队项目 · #-first01')).toBeTruthy()
  expect(review.queryByText('包内项目 · 同名团队项目 · #-second2')).toBeNull()
  expect((review.getByRole('button', { name: '确认接收' }) as HTMLButtonElement).disabled).toBe(true)
})

it.each(['missing', 'not-task-project', 'mapped-too', 'removed'])('拒绝不合法的包内项目关联 %s', async scenario => {
  const { open, options } = setup()
  options.sourceProjectLink = scenario
  const page = await open()
  click('接收')
  fireEvent.change(page.getByLabelText('选择 .fwhandoff 文件'), { target: { files: [new File(['{"version":1}'], '异常关系.fwhandoff')] } })
  await page.findByText('异常关系.fwhandoff')
  click('预检接收包')
  await page.findByText('无法核实交接结果，请重试。')
  expect(page.queryByRole('button', { name: '确认接收' })).toBeNull()
  expect(calls(commands.apply)).toHaveLength(0)
})

it('在离线交接预览任务、稳定附件、角色和期限，再手动另存本地文件', async () => {
  const { open, options } = setup()
  const page = await open()
  fireEvent.click(page.getByRole('checkbox', { name: '校核图纸' }))
  fireEvent.click(await page.findByRole('checkbox', { name: '附件 合同.txt' }))
  change('角色', '复核')
  change('期限', '2027-05-04')
  click('生成出包预览')
  expect(await page.findByText('送审校核')).toBeTruthy()
  expect(page.getByText('复核图纸.txt', { exact: false })).toBeTruthy()
  expect(page.getByText(/摘要.*认证/)).toBeTruthy()
  expect(calls(commands.preview)).toMatchObject([{ version: 1, session: 'session', query: {
    spaceId: 's', expectedRevision: 1, tasks: [{ todoId: 'todo-a', role: '复核', dueDate: '2027-05-04', attachmentIds: ['obj-f1'] }],
  } }])
  expect(calls(commands.export)).toHaveLength(0)
  options.saveError = 'CANCELLED'
  click('另存交接包')
  expect(await page.findByText('已取消另存。')).toBeTruthy()
  options.saveError = ''
  click('另存交接包')
  expect(await page.findByText('已另存 交接包.fwhandoff')).toBeTruthy()
  expect(calls(commands.export)).toHaveLength(2)
  expect(calls(commands.export)[0]).toEqual(calls(commands.export)[1])
  expect(calls('hub_state_read')).toHaveLength(2)
})

it('接收重新核对人员和项目映射，保双确认后可定位任务、另存附件和生成回执', async () => {
  const { open } = setup()
  const page = await open()
  click('接收')
  const file = new File(['{"version":1}'], '任务.fwhandoff')
  fireEvent.change(page.getByLabelText('选择 .fwhandoff 文件'), { target: { files: [file] } })
  await page.findByText('任务.fwhandoff')
  click('预检接收包')
  expect(await page.findByText('本地条目 · 本机待办')).toBeTruthy()
  change('角色 复核', 'c1')
  change('本地目标项目（可选）', 'p')
  expect(page.queryByRole('button', { name: '确认接收' })).toBeNull()
  click('预检接收包')
  expect((await page.findByRole<HTMLButtonElement>('button', { name: '确认接收' })).disabled).toBe(true)
  fireEvent.click(page.getByRole('checkbox', { name: '保留本地记录及接收副本' }))
  click('确认接收')
  await page.findByText('已接收交接包。')
  expect(calls(commands.receive)[1]).toMatchObject({ query: { expectedRevision: 1, text: '{"version":1}', projectId: 'p', roleMappings: { 复核: 'c1' } } })
  expect(calls(commands.apply)).toMatchObject([{ input: { previewId: 'receive-2', keepBoth: true }, guard: { expectedRevision: 1 } }])
  expect(calls('hub_state_read')).toHaveLength(2)
  click('预检接收包')
  expect(await page.findByText('此包已接收。')).toBeTruthy()
  expect(page.queryByRole('button', { name: '确认接收' })).toBeNull()
  expect(calls(commands.apply)).toHaveLength(1)
  click('交接记录')
  expect(await page.findByText('送审校核（接收副本） · 任务')).toBeTruthy()
  click('另存附件 复核图纸.txt')
  await page.findByText('已另存 核对副本.txt')
  expect(calls(commands.attachment)).toMatchObject([{ input: { packageId: 'package-1', todoId: 'todo-local-review', attachmentId: 'safe-file' },
    guard: { expectedRevision: 2 } }])
  fireEvent.click(await page.findByRole('button', { name: '生成回执预览' }))
  fireEvent.click(await page.findByRole('button', { name: '另存回执包' }))
  await page.findByText('已另存 回执包.fwhandoff')
  expect(calls(commands.receipt)).toMatchObject([{ query: { packageId: 'package-1', expectedRevision: 3 } }])
  expect(calls(commands.export)).toMatchObject([{ input: { previewId: 'receipt-proof' }, guard: { expectedRevision: 3 } }])
  fireEvent.click(await page.findByRole('button', { name: '定位任务' }))
  const task = await screen.findByText('送审校核（接收副本）')
  expect(task.closest('[data-search-object]')?.getAttribute('data-search-current')).toBe('true')
})

it('超限和无效 UTF-8 文件不到宿主，错误基线不开放接收确认', async () => {
  const { open, options } = setup()
  const page = await open()
  click('接收')
  const input = page.getByLabelText('选择 .fwhandoff 文件')
  const large = new File(['x'], '大包.fwhandoff')
  Object.defineProperty(large, 'size', { value: handoffLimit + 1 })
  fireEvent.change(input, { target: { files: [large] } })
  await page.findByText(/超出交接上限/)
  const malformed = new File([new Uint8Array([0xc0, 0xaf])], '损坏.fwhandoff')
  fireEvent.change(input, { target: { files: [malformed] } })
  await page.findByText(/有效的 UTF-8/)
  expect(calls(commands.receive)).toHaveLength(0)
  expect(page.queryByRole('button', { name: '确认接收' })).toBeNull()
  fireEvent.change(input, { target: { files: [new File(['{"version":1}'], '增量.fwhandoff')] } })
  await page.findByText('增量.fwhandoff')
  options.receiveError = 'HANDOFF_BASE_MISMATCH'
  click('预检接收包')
  await page.findByText(/基线不匹配/)
  expect(calls(commands.apply)).toHaveLength(0)
})

it('增量基线只允许尚未被后续包采用的发送记录，预览提示本地保留移出项', async () => {
  const { open, options } = setup()
  options.entries = [
    entry({ packageId: 'previous' }),
    entry({ packageId: 'current-tip', kind: 'delta', basePackageId: 'previous', createdAt: 1780000100000 }),
    entry({ packageId: 'incoming', direction: 'received' }),
    entry({ packageId: 'pending-tip', pending: true }),
  ]
  const page = await open()
  const baseline = page.getByLabelText('包类型与基线')
  await within(baseline).findByRole('option', { name: /current-/ })
  expect(within(baseline).getAllByRole('option').map(option => option.getAttribute('value'))).toEqual(['', 'current-tip'])
  change('包类型与基线', 'current-tip')
  click('生成出包预览')
  expect(await page.findByText(/增量包移出的条目会保留/)).toBeTruthy()
  expect(calls(commands.preview)).toMatchObject([{ query: { basePackageId: 'current-tip', tasks: [] } }])
  expect(calls(commands.export)).toHaveLength(0)
})

it('另存结果未决时刷新工作台撤下旧预览，重试仍按原修订与原操作号', async () => {
  const { open, options } = setup()
  const page = await open()
  fireEvent.click(page.getByRole('checkbox', { name: '校核图纸' }))
  click('生成出包预览')
  await page.findByText('送审校核')
  options.saveError = 'STORAGE_ERROR'
  click('另存交接包')
  await page.findByRole('button', { name: '重试原操作' })
  options.revision = 2
  await act(async () => { window.dispatchEvent(new Event('folderweave-hub-inbox-changed')) })
  expect(page.queryByText('送审校核')).toBeNull()
  expect(page.getByRole<HTMLInputElement>('checkbox', { name: '校核图纸' }).checked).toBe(true)
  options.saveError = ''
  click('重试原操作')
  await page.findByText('已另存 交接包.fwhandoff')
  expect(calls(commands.export)).toHaveLength(2)
  expect(calls(commands.export)[0]).toEqual(calls(commands.export)[1])
  expect(calls(commands.export)[1]).toMatchObject({ guard: { expectedRevision: 1 } })
})
