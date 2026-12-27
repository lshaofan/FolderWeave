// @vitest-environment jsdom
import { act, cleanup, fireEvent, render, screen, waitFor, within } from '@testing-library/react'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import type { invoke } from '@tauri-apps/api/core'
import { createDefaultHubState, type HubState, type HubWriteGuard } from '../bridge/hub'
import { CLOSE_PROMPT_REMEMBERED_STORAGE_KEY } from '../bridge/windowControl'
import { HubShell, type HubShellProps } from './HubShell'

// 旧宿主没有分页命令，保留对原目录读取、撤权和回跳的兼容回归。
const send = vi.hoisted(() => vi.fn<typeof invoke>())
vi.mock('@tauri-apps/api/core', () => ({
  invoke: (cmd: string, args: Record<string, unknown>) => {
    // 窗口注册和注销独立于业务命令，不消耗按顺序安排的读取和写入回执。
    if (cmd === 'hub_knowledge_editor') return Promise.resolve()
    if (cmd === 'hub_folder_page') return Promise.reject('Command hub_folder_page not found')
    return send(cmd, args)
  },
}))
const expired = vi.fn()
const shell = (activeId: string, session = activeId, mode: HubShellProps['workspace']['mode'] = 'organize', language: 'zh' | 'en' = 'zh') => (
  <HubShell
    host={{ version: '0.1.0', protocol: 1, capabilities: ['hub'] }}
    workspace={{ session, activeId, mode, spaces: [{ id: activeId, name: activeId }] }}
    language={language}
    restoreFocus={false}
    themePrefs={{
      activeTheme: 'su_bai', followSystem: false, density: 'comfortable',
      highContrast: false, reducedMotion: false, installedThemeName: null,
    }}
    onThemeChange={vi.fn()} onWorkspaceChange={vi.fn()} onToggleLanguage={vi.fn()}
    onExpired={expired} onOpenFolderPage={vi.fn()} onOpenLegacySuite={vi.fn()} onOpenSpaceFile={vi.fn()}
  />
)

const state = (spaceId: string, revision: number) => ({ ...createDefaultHubState(spaceId), revision })

type PrefsRequest = { session: string; prefs: HubState['prefs']; guard: HubWriteGuard }
const preferenceWrites = () => send.mock.calls.filter(([cmd]) => cmd === 'hub_prefs_save').map(([, args]) => args as PrefsRequest)

function openPreferenceSection(label: string) {
  fireEvent.click(screen.getByRole('button', { name: '设置' }))
  fireEvent.click(screen.getByRole('button', { name: label }))
}

it('连续设置输入合并到获得回执后的修订，保留最新文字以及快速改动', async () => {
  let saved = state('A', 4)
  let finishFirst: (() => void) | undefined
  send.mockImplementation(async (cmd, args) => {
    if (cmd !== 'hub_prefs_save') return saved
    const { prefs } = args as PrefsRequest
    if (preferenceWrites().length === 1) await new Promise<void>(done => { finishFirst = done })
    saved = { ...saved, prefs, revision: saved.revision + 1 }
    return saved
  })
  render(shell('A'))
  await screen.findByLabelText('快速添加待办')
  openPreferenceSection('项目详情')
  const name = screen.getByRole('textbox', { name: '所属部门的显示名称' })
  fireEvent.change(name, { target: { value: '建设' } })
  fireEvent.change(name, { target: { value: '建设单' } })
  fireEvent.change(name, { target: { value: '建设单位' } })
  fireEvent.change(screen.getByRole('combobox', { name: '所属部门的显示方式' }), { target: { value: 'nonEmpty' } })
  expect(name).toHaveProperty('value', '建设单位')
  expect(preferenceWrites()).toHaveLength(1)
  await act(async () => finishFirst?.())
  await waitFor(() => expect(preferenceWrites()).toHaveLength(2))
  expect(preferenceWrites()).toMatchObject([
    { guard: { spaceId: 'A', expectedRevision: 4, operationId: expect.any(String) }, prefs: { fieldLabels: { department: { label: '建设' } } } },
    { guard: { spaceId: 'A', expectedRevision: 5, operationId: expect.any(String) }, prefs: { fieldLabels: { department: { label: '建设单位', visibility: 'nonEmpty' } } } },
  ])
  expect(preferenceWrites()[0]!.guard.operationId).not.toBe(preferenceWrites()[1]!.guard.operationId)
})

it.each(['STALE_REVISION', 'OPERATION_CONFLICT'])('侧栏保存被拒后重读可信偏好并丢弃未提交的改动 %s', async code => {
  let saved = state('A', 4)
  let rejectFirst: (() => void) | undefined
  send.mockImplementation(async (cmd, args) => {
    if (cmd !== 'hub_prefs_save') return saved
    const { prefs } = args as PrefsRequest
    if (preferenceWrites().length === 1) {
      await new Promise<void>(done => { rejectFirst = done })
      saved = { ...saved, revision: 5, prefs: { ...saved.prefs, autoBackupEnabled: true } }
      throw { code }
    }
    saved = { ...saved, prefs, revision: saved.revision + 1 }
    return saved
  })
  render(shell('A'))
  await screen.findByLabelText('快速添加待办')
  openPreferenceSection('侧边栏')
  fireEvent.click(screen.getByRole('button', { name: '收起侧边栏' }))
  fireEvent.click(screen.getByLabelText('待办', { selector: 'input' }))
  await act(async () => rejectFirst?.())
  await screen.findByRole('button', { name: '收起侧边栏' })
  expect(preferenceWrites()).toHaveLength(1)
  expect(screen.getByLabelText('待办', { selector: 'input' })).toHaveProperty('checked', true)
  expect(send.mock.calls.filter(([cmd]) => cmd === 'hub_state_read')).toHaveLength(2)
  fireEvent.click(screen.getByLabelText('知识库', { selector: 'input' }))
  await waitFor(() => expect(preferenceWrites()[1]).toMatchObject({ guard: { spaceId: 'A', expectedRevision: 5 },
    prefs: { sidebarCollapsed: false, sidebarShowTodos: true, sidebarShowKnowledge: false, autoBackupEnabled: true } }))
})

it('关闭动作照常执行，冲突的关闭偏好不记为默认', async () => {
  localStorage.removeItem(CLOSE_PROMPT_REMEMBERED_STORAGE_KEY)
  let saved = state('A', 4)
  send.mockImplementation(async cmd => {
    if (cmd === 'hub_prefs_save') {
      saved = { ...saved, revision: 5 }
      throw { code: 'STALE_REVISION' }
    }
    return saved
  })
  render(shell('A'))
  await screen.findByLabelText('快速添加待办')
  fireEvent(window, new Event('folderweave-window-close-requested'))
  const prompt = within(await screen.findByRole('dialog'))
  fireEvent.click(prompt.getByRole('radio', { name: /直接退出织档/ }))
  fireEvent.click(prompt.getByRole('button', { name: '确定' }))
  await waitFor(() => expect(send.mock.calls.some(([cmd]) => cmd === 'app_quit_now')).toBe(true))
  expect(preferenceWrites()).toMatchObject([{ guard: { spaceId: 'A', expectedRevision: 4, operationId: expect.any(String) }, prefs: { closeBehavior: 'quit' } }])
  expect(localStorage.getItem(CLOSE_PROMPT_REMEMBERED_STORAGE_KEY)).not.toBe('true')
  fireEvent(window, new Event('folderweave-window-close-requested'))
  expect(within(await screen.findByRole('dialog')).getByRole('radio', { name: /最小化到系统托盘/ })).toHaveProperty('checked', true)
})

it('收集箱刷新失败时设置仍不可写，可在当前页面重读修订后保存', async () => {
  let saved = state('A', 4)
  let finishRead: (() => void) | undefined
  send.mockImplementation(async (cmd, args) => {
    if (cmd === 'hub_state_read' && saved.revision === 4 && send.mock.calls.filter(([name]) => name === cmd).length > 1) {
      await new Promise<void>(done => { finishRead = done })
      saved = { ...saved, revision: 8, prefs: { ...saved.prefs, autoBackupEnabled: true } }
      throw { code: 'STORAGE_ERROR' }
    }
    if (cmd === 'hub_prefs_save') {
      saved = { ...saved, revision: saved.revision + 1, prefs: (args as PrefsRequest).prefs }
    }
    return saved
  })
  render(shell('A'))
  await screen.findByLabelText('快速添加待办')
  openPreferenceSection('侧边栏')
  fireEvent(window, new Event('folderweave-hub-inbox-changed'))
  expect(screen.getByRole('button', { name: '收起侧边栏' })).toHaveProperty('disabled', true)
  expect(screen.getByLabelText('待办', { selector: 'input' })).toHaveProperty('disabled', true)
  await act(async () => finishRead?.())
  expect(preferenceWrites()).toHaveLength(0)
  fireEvent.click(await screen.findByRole('button', { name: '刷新工作台' }))
  const checkbox = await screen.findByLabelText('待办', { selector: 'input' })
  await waitFor(() => expect(checkbox).toHaveProperty('disabled', false))
  fireEvent.click(checkbox)
  await waitFor(() => expect(preferenceWrites()).toMatchObject([{ guard: { expectedRevision: 8, spaceId: 'A' },
    prefs: { autoBackupEnabled: true, sidebarShowTodos: false } }]))
})

it('切换空间后忽略旧偏好回执和排队编辑', async () => {
  let finishOld: (() => void) | undefined
  const original = state('A', 4)
  const other = state('B', 9)
  send.mockImplementation(async (cmd, args) => {
    if (cmd === 'hub_prefs_save') {
      const { session, prefs } = args as PrefsRequest
      if (session === 'A') {
        await new Promise<void>(done => { finishOld = done })
        return { ...original, revision: 5, prefs }
      }
      return { ...other, revision: 10, prefs }
    }
    return (args as { session?: string })?.session === 'B' ? other : original
  })
  const { rerender } = render(shell('A'))
  await screen.findByLabelText('快速添加待办')
  openPreferenceSection('项目详情')
  fireEvent.change(screen.getByRole('textbox', { name: '所属部门的显示名称' }), { target: { value: '旧空间' } })
  fireEvent.change(screen.getByRole('textbox', { name: '所属部门的显示名称' }), { target: { value: '旧空间排队' } })
  rerender(shell('B'))
  await screen.findByLabelText('快速添加待办')
  await act(async () => finishOld?.())
  expect(preferenceWrites()).toHaveLength(1)
  openPreferenceSection('项目详情')
  const name = screen.getByRole('textbox', { name: '所属部门的显示名称' })
  expect(name).toHaveProperty('value', '所属部门')
  fireEvent.change(name, { target: { value: '新空间' } })
  await waitFor(() => expect(preferenceWrites()[1]).toMatchObject({ session: 'B', guard: { spaceId: 'B', expectedRevision: 9 },
    prefs: { fieldLabels: { department: { label: '新空间' } } } }))
})

function todoState() {
  const original = state('A', 3)
  original.todos.push({
    id: 't1', title: '核对清单', completed: false, dueDate: null, projectId: null, priority: 'medium',
    tags: [], kind: 'todo', progress: 0, subtasks: [], sourceNoteId: null, completedAt: null, createdAt: 1, updatedAt: 1,
  })
  return original
}

function projectState() {
  const initial = state('A', 1)
  initial.projects.push({
    id: 'p1', name: '项目甲', notes: '', department: '', code: '', projectType: '', stageId: 'stage-plan',
    progress: 0, manualProgress: false, startDate: null, dueDate: null, members: [], folders: [], inboxItems: [],
    pinned: false, lastOpenedAt: 0, updatedAt: 0, createdAt: 0,
    canvasMeta: { nodeStyles: {}, hiddenExts: [], topics: [], links: [], freeCards: [{
      id: 'card-1', kind: 'note', title: '画布便笺', content: '原便笺', x: 10, y: 10, color: '', createdAt: 1,
    }] },
  })
  return initial
}

function previewIdentity(args: unknown) {
  const { query } = args as { query: { folderId: string; expectedRevision: number; selector: { relPath: string[] } } }
  return { ...query, stableId: 'file-' + query.folderId, catalogRevision: 'c1', revision: query.expectedRevision, relPath: query.selector.relPath }
}

function linkedState() {
  const initial = projectState()
  initial.projects[0]!.folders = ['f0', 'f1'].map((id, index) => ({
    id, name: '项目文件', displayPath: '/private/' + id, linkedAt: 0,
    status: 'available', kind: index ? 'linked' : 'primary',
  }))
  return initial
}

const listings = (folderId: string, name = '合同.txt') => ({
  folderId, relPath: [], totalCount: 1, truncated: false,
  entries: [{ name, kind: 'file', ext: 'txt', sizeBytes: 1, childCount: null, modifiedAt: null, relPath: [name] }],
})

async function addQuickTodo(title: string) {
  const input = await screen.findByLabelText('快速添加待办')
  fireEvent.change(input, { target: { value: title } })
  fireEvent.keyDown(input, { key: 'Enter' })
  return input as HTMLInputElement
}

beforeEach(() => { send.mockReset(); expired.mockReset() })
afterEach(cleanup)

describe('工作台空间与写入修订', () => {
  it.each(['success', 'error'])('切空间时立即清空旧草稿并丢弃旧写回执 %s', async result => {
    let finish!: () => void
    send.mockResolvedValueOnce(state('A', 4)).mockImplementationOnce(() => new Promise((resolve, reject) => {
      finish = () => result === 'success'
        ? resolve({ ...state('A', 5), prefs: { ...state('A', 5).prefs, sidebarCollapsed: true } })
        : reject({ code: 'STALE_SESSION' })
    })).mockResolvedValueOnce(state('B', 0))
    const { rerender } = render(shell('A'))
    await addQuickTodo('甲空间草稿')
    expect(send.mock.calls.map(([cmd]) => cmd)).toEqual(['hub_state_read', 'hub_todo_upsert'])
    rerender(shell('B'))
    expect(screen.queryByDisplayValue('甲空间草稿')).toBeNull()
    await screen.findByLabelText('快速添加待办')
    await act(async () => {
      finish()
      await send.mock.results[1]!.value.catch(() => undefined)
    })
    expect(screen.queryByRole('alert')).toBeNull()
    expect(expired).not.toHaveBeenCalled()
    expect(screen.getByText('最近项目')).toBeTruthy()
  })

  it('保存结果不明时重试原请求，成功后下一次提交使用新操作号和新修订', async () => {
    send.mockResolvedValueOnce(state('A', 4)).mockRejectedValueOnce(new Error('private'))
      .mockResolvedValueOnce(state('A', 5)).mockResolvedValueOnce(state('A', 6))
    render(shell('A'))
    const input = await addQuickTodo('复核清单')
    fireEvent.click(await screen.findByRole('button', { name: '重试保存' }))
    expect(input.value).toBe('复核清单')
    await waitFor(() => expect((screen.getByLabelText('快速添加待办') as HTMLInputElement).value).toBe(''))
    await addQuickTodo('复核清单')
    const writes = send.mock.calls.filter(([cmd]) => cmd === 'hub_todo_upsert').map(([, args]) => args)
    expect(writes[0]).toMatchObject({ guard: { spaceId: 'A', expectedRevision: 4, operationId: expect.any(String) } })
    expect(writes[1]).toEqual(writes[0])
    expect(writes[2]).toMatchObject({ guard: { spaceId: 'A', expectedRevision: 5, operationId: expect.any(String) } })
    expect(writes[2]).not.toMatchObject({ guard: { operationId: (writes[0] as { guard: { operationId: string } }).guard.operationId } })
  })

  it('旧写不重放，刷新失败可再次重读，成功后使用最新修订', async () => {
    send.mockResolvedValueOnce(state('A', 1)).mockRejectedValueOnce({ code: 'STALE_REVISION' })
      .mockRejectedValueOnce(new Error('private')).mockResolvedValueOnce(state('A', 7))
      .mockResolvedValueOnce(state('A', 8))
    render(shell('A'))
    await addQuickTodo('旧待办')
    expect((await screen.findByRole('alert')).textContent).toContain('其他窗口')
    expect(screen.queryByText('重试保存')).toBeNull()
    fireEvent.click(screen.getByRole('button', { name: '刷新工作台' }))
    fireEvent.click(await screen.findByRole('button', { name: '重新加载' }))
    await addQuickTodo('重新选择')
    expect(send.mock.calls.map(([cmd]) => cmd)).toEqual([
      'hub_state_read', 'hub_todo_upsert', 'hub_state_read', 'hub_state_read', 'hub_todo_upsert',
    ])
    expect(send.mock.calls.at(-1)?.[1]).toMatchObject({ guard: { expectedRevision: 7 } })
  })

  it('另一个写回执带回更新后，重命名沿用开始编辑时的修订', async () => {
    const original = todoState()
    const latest = structuredClone(original)
    latest.revision = 7
    latest.todos[0]!.title = '另一窗口的标题'
    send.mockResolvedValueOnce(original).mockResolvedValueOnce(latest).mockRejectedValueOnce({ code: 'STALE_REVISION' })
    render(shell('A'))
    await screen.findByLabelText('快速添加待办')
    fireEvent.click(screen.getByRole('button', { name: /^待办\s*1$/ }))
    fireEvent.doubleClick(await screen.findByText('核对清单'))
    const edit = screen.getByDisplayValue('核对清单')
    fireEvent.change(edit, { target: { value: '本地草稿' } })
    await act(async () => { fireEvent.click(screen.getByTitle('收起侧边栏')) })
    fireEvent.keyDown(edit, { key: 'Enter' })
    expect(send.mock.calls.at(-1)?.[1]).toMatchObject({ guard: { expectedRevision: 3 } })
    expect((await screen.findByRole('alert')).textContent).toContain('其他窗口')
    expect(screen.queryByDisplayValue('本地草稿')).not.toBeNull()
  })

  it('画布便笺以获得焦点时的修订提交，冲突后不显示新卡片或成功提示', async () => {
    const initial = projectState()
    let finish!: () => void
    send.mockResolvedValueOnce(initial).mockImplementationOnce(() => new Promise(resolve => {
      finish = () => resolve({ ...initial, revision: 3 })
    })).mockRejectedValueOnce({ code: 'STALE_REVISION' })
    render(shell('A'))
    fireEvent.click(await screen.findByTitle('项目甲'))
    const note = await screen.findByDisplayValue('原便笺')
    fireEvent.focus(note)
    fireEvent.change(note, { target: { value: '我的便笺' } })
    await act(async () => { finish() })
    fireEvent.blur(note)
    expect(send.mock.calls.at(-1)).toMatchObject(['hub_project_canvas_meta_save', {
      projectId: 'p1', guard: { expectedRevision: 1, spaceId: 'A' },
      canvasMeta: { freeCards: [{ content: '我的便笺' }] },
    }])
    await screen.findByRole('alert')
    fireEvent.doubleClick(screen.getByText('关联项目文件夹').closest('.hub-pcanvas-stage')!)
    expect(screen.getAllByText('画布便笺')).toHaveLength(1)
    expect(screen.queryByText('已在画布添加便笺')).toBeNull()
  })

  it.each([
    ['NOT_FOUND', '失联'], ['AMBIGUOUS', '多个'], ['ACCESS_DENIED', '访问权限'],
    ['VOLUME_OFFLINE', '离线'], ['UNBOUND', '重新选择'], ['IDENTITY_CHANGED', '身份已变化'],
    ['READ_ONLY', '只读'], ['OPERATION_CONFLICT', '操作号冲突'],
  ])('宿主拒绝 %s 时保留输入，显示脱敏原因，不允许直接重放', async (code, reason) => {
    send.mockResolvedValueOnce(state('A', 2)).mockRejectedValueOnce({ code, message: '/private/secret' })
    render(shell('A'))
    const input = await addQuickTodo('未保存的输入')
    const alert = await screen.findByRole('alert')
    expect(alert.textContent).toContain(reason)
    expect(alert.textContent).not.toContain('private')
    expect(screen.queryByText('重试保存')).toBeNull()
    expect(input.value).toBe('未保存的输入')
  })

  it('切入只读时隔离旧写入并禁止提交', async () => {
    send.mockResolvedValueOnce(state('A', 2)).mockResolvedValueOnce(state('A', 3))
    const { rerender } = render(shell('A'))
    const input = await screen.findByLabelText('快速添加待办')
    fireEvent.change(input, { target: { value: '草稿' } })
    rerender(shell('A', 'new', 'readOnly'))
    const locked = await screen.findByLabelText('快速添加待办')
    expect((locked as HTMLInputElement).disabled).toBe(true)
    expect((locked as HTMLInputElement).value).toBe('')
    expect(send.mock.calls.map(([cmd]) => cmd)).toEqual(['hub_state_read', 'hub_state_read'])
  })

  it('错误空间的读取不显示为可写空工作台', async () => {
    send.mockResolvedValueOnce(state('B', 2))
    render(shell('A'))
    await waitFor(() => expect(expired).toHaveBeenCalledTimes(1))
    expect(screen.queryByLabelText('快速添加待办')).toBeNull()
    expect((screen.getByLabelText('新建项目') as HTMLButtonElement).disabled).toBe(true)
  })

  it('画布等待宿主确认后才更新，迟到的旧回执不降低下一次写入修订', async () => {
    const initial = projectState()
    let finish!: () => void
    const committed = structuredClone(initial)
    committed.revision = 5
    committed.projects[0]!.canvasMeta!.freeCards = []
    send.mockResolvedValueOnce(initial)
      .mockImplementationOnce(() => new Promise(resolve => { finish = () => resolve({ ...initial, revision: 2 }) }))
      .mockRejectedValueOnce(new Error('ack lost')).mockResolvedValueOnce(committed)
      .mockRejectedValueOnce({ code: 'READ_ONLY' })
    render(shell('A'))
    fireEvent.click(await screen.findByTitle('项目甲'))
    fireEvent.click(await screen.findByRole('button', { name: '移除画布卡片' }))
    const retry = await screen.findByRole('button', { name: '重试保存' })
    expect(screen.queryByDisplayValue('原便笺')).not.toBeNull()
    fireEvent.click(retry)
    await waitFor(() => expect(screen.queryByDisplayValue('原便笺')).toBeNull())
    expect(send.mock.calls[2]).toEqual(send.mock.calls[3])
    await act(async () => { finish() })
    expect(screen.queryByDisplayValue('原便笺')).toBeNull()
    fireEvent.doubleClick(screen.getByText('关联项目文件夹').closest('.hub-pcanvas-stage')!)
    expect(send.mock.calls.at(-1)).toMatchObject(['hub_project_canvas_meta_save', {
      projectId: 'p1', guard: { expectedRevision: 5, spaceId: 'A' },
    }])
    await screen.findByRole('alert')
    expect(screen.queryByText('已在画布添加便笺')).toBeNull()
  })

  it('已保存的便笺随宿主刷新，单纯聚焦失焦不写回旧内容', async () => {
    const initial = projectState()
    const saved = structuredClone(initial)
    saved.revision = 3
    saved.projects[0]!.canvasMeta!.freeCards[0]!.content = '我的便笺'
    const latest = structuredClone(saved)
    latest.revision = 4
    latest.projects[0]!.canvasMeta!.freeCards[0]!.content = '其他窗口的新内容'
    send.mockResolvedValueOnce(initial).mockResolvedValueOnce({ ...initial, revision: 2 })
      .mockResolvedValueOnce(saved).mockResolvedValueOnce(latest)
    render(shell('A'))
    fireEvent.click(await screen.findByTitle('项目甲'))
    const note = await screen.findByDisplayValue('原便笺')
    fireEvent.focus(note)
    fireEvent.change(note, { target: { value: '我的便笺' } })
    await act(async () => { fireEvent.blur(note) })
    await act(async () => { fireEvent.click(screen.getByTitle('收起侧边栏')) })
    expect((note as HTMLTextAreaElement).value).toBe('其他窗口的新内容')
    fireEvent.focus(note)
    fireEvent.blur(note)
    expect(send.mock.calls.filter(([cmd]) => cmd === 'hub_project_canvas_meta_save')).toHaveLength(1)
  })

  it.each(['列表', '日历'])('%s重试成功保留用户在等待时填写的下一条待办', async view => {
    let attempt = 0
    send.mockImplementation(async cmd => {
      if (cmd === 'work_calendar_read') return { spaceId: 'A', revision: 1, entries: [], reviews: [] }
      if (cmd === 'hub_state_read') return state('A', 2)
      if (cmd !== 'hub_todo_upsert') throw new Error(String(cmd))
      if (++attempt === 1) throw new Error('ack lost')
      return state('A', 3)
    })
    render(shell('A'))
    await screen.findByLabelText('快速添加待办')
    fireEvent.click(screen.getByRole('button', { name: /^待办$/ }))
    if (view === '日历') fireEvent.click(screen.getByText('日历'))
    const input = await screen.findByPlaceholderText(/添加待办/) as HTMLInputElement
    fireEvent.change(input, { target: { value: '上一条' } })
    fireEvent.keyDown(input, { key: 'Enter' })
    const retry = await screen.findByRole('button', { name: '重试保存' })
    fireEvent.change(input, { target: { value: '下一条' } })
    await act(async () => { fireEvent.click(retry) })
    const saves = send.mock.calls.filter(([cmd]) => cmd === 'hub_todo_upsert')
    expect(saves).toHaveLength(2)
    expect(saves[0]).toEqual(saves[1])
    expect(input.value).toBe('下一条')
  })

  it('删除待办需要原修订和操作号，重试同参，过期后不移除待办', async () => {
    send.mockResolvedValueOnce(todoState()).mockRejectedValueOnce(new Error('ack lost'))
      .mockRejectedValueOnce({ code: 'STALE_REVISION' })
    render(shell('A'))
    await screen.findByLabelText('快速添加待办')
    fireEvent.click(screen.getByRole('button', { name: /^待办\s*1$/ }))
    fireEvent.click(await screen.findByRole('button', { name: '删除待办' }))
    expect(send.mock.calls[1]).toMatchObject(['hub_todo_delete', {
      todoId: 't1', guard: { spaceId: 'A', expectedRevision: 3, operationId: expect.any(String) },
    }])
    fireEvent.click(await screen.findByRole('button', { name: '重试保存' }))
    await waitFor(() => expect(screen.getByRole('alert').textContent).toContain('其他窗口'))
    expect(send.mock.calls[1]).toEqual(send.mock.calls[2])
    expect(screen.getByText('核对清单')).toBeTruthy()
  })

  it.each(['organize', 'readOnly', 'manage'] as const)('%s 模式的原件操作与管理数据入口分开授权', async mode => {
    const original = linkedState()
    send.mockImplementation(async (cmd, args) => cmd === 'hub_project_folder_entries'
      ? listings((args as { folderId: string }).folderId) : original)
    render(shell('A', 'A', mode))
    fireEvent.click(await screen.findByTitle('项目甲'))
    const file = (await screen.findAllByTitle('合同.txt'))[0]!
    const canManage = mode === 'manage'
    expect((screen.getByText(/新建项目文件夹/).closest('button') as HTMLButtonElement).disabled).toBe(!canManage)
    fireEvent.contextMenu(file)
    for (const name of [/^移动到/, /^移入回收站/, /^重命名/]) {
      expect((screen.getByRole('menuitem', { name }) as HTMLButtonElement).disabled).toBe(!canManage)
    }
    expect((screen.getByRole('menuitem', { name: /^待办/ }) as HTMLButtonElement).disabled).toBe(mode === 'readOnly')
    fireEvent.keyDown(window, { key: 'Escape' })
    fireEvent.contextMenu(screen.getAllByTitle('项目文件')[0]!)
    const create = screen.getByRole('menuitem', { name: /^新建/ })
    if (mode === 'readOnly') {
      expect((create as HTMLButtonElement).disabled).toBe(true)
    } else {
      fireEvent.mouseEnter(create)
      expect((screen.getByRole('menuitem', { name: '新建文件夹' }) as HTMLButtonElement).disabled).toBe(!canManage)
      expect((screen.getByRole('menuitem', { name: '新建主题' }) as HTMLButtonElement).disabled).toBe(false)
    }
  })

  it('撤权清空该目录缓存和预览，拒绝迟到回执，保留另一同名目录，重试可重读', async () => {
    const initial = linkedState()
    let finish!: () => void
    let preview!: () => void
    let reads = 0
    send.mockImplementation(async (cmd, args) => {
      const { folderId } = args as { folderId: string }
      if (cmd === 'hub_target_resolve') return previewIdentity(args)
      if (cmd === 'hub_project_file_preview') return new Promise(resolve => {
        preview = () => resolve({ folderId, relPath: ['合同.txt'], kind: 'text', name: '合同.txt', text: '迟到的预览' })
      })
      if (cmd !== 'hub_project_folder_entries') return initial
      if (folderId === 'f0') {
        reads++
        if (reads === 2) return new Promise(resolve => { finish = () => resolve(listings('f0', '过期.txt')) })
        if (reads === 3) throw { code: 'ACCESS_DENIED', message: '/private/secret' }
        if (reads === 4) return listings('f0', '重新授权.txt')
      }
      return listings(folderId)
    })
    render(shell('A'))
    fireEvent.click(await screen.findByTitle('项目甲'))
    const files = await screen.findAllByTitle('合同.txt')
    expect(files).toHaveLength(2)
    fireEvent.click(files[0]!)
    const refresh = screen.getAllByLabelText('刷新目录')[0]!
    fireEvent.click(refresh)
    await act(async () => { fireEvent.click(refresh) })
    expect(screen.queryAllByTitle('合同.txt')).toHaveLength(1)
    expect(screen.queryByText('/private/f0')).toBeNull()
    expect(screen.getByText('/private/f1')).toBeTruthy()
    expect(screen.getByRole('alert').textContent).toContain('访问权限')
    expect(screen.getByRole('alert').textContent).not.toContain('/private')
    await act(async () => { finish(); preview() })
    expect(screen.queryByText('过期.txt')).toBeNull()
    expect(screen.queryByText('迟到的预览')).toBeNull()
    fireEvent.click(screen.getByRole('button', { name: '重试' }))
    expect(await screen.findByTitle('重新授权.txt')).toBeTruthy()
    expect(screen.queryByRole('alert')).toBeNull()
  })

  it('工作台状态变为离线后关闭该根的预览、列表和路径，保留其他根', async () => {
    const initial = linkedState()
    const offline = structuredClone(initial)
    offline.revision++
    offline.projects[0]!.folders[0]!.status = 'offline'
    let previews = 0
    send.mockImplementation(async (cmd, args) => {
      const { folderId } = args as { folderId: string }
      if (cmd === 'hub_target_resolve') return previewIdentity(args)
      if (cmd === 'hub_prefs_save') return offline
      if (cmd === 'hub_state_read' && previews) return { ...initial, revision: offline.revision + 1 }
      if (cmd === 'hub_project_folder_entries') return listings(folderId)
      if (cmd === 'hub_project_file_preview') return {
        folderId, relPath: ['合同.txt'], kind: 'text', name: '合同.txt', text: ++previews === 1 ? '仅甲目录可读' : '甲目录重新授权后',
        warnings: [], pages: [], rows: [], archiveEntries: [], sizeBytes: 10, ext: 'txt',
      }
      return initial
    })
    render(shell('A'))
    fireEvent.click(await screen.findByTitle('项目甲'))
    fireEvent.click((await screen.findAllByTitle('合同.txt'))[0]!)
    await screen.findByText('仅甲目录可读')
    await act(async () => { fireEvent.click(screen.getByTitle('收起侧边栏')) })
    expect(screen.queryByText('仅甲目录可读')).toBeNull()
    expect(screen.queryByText('/private/f0')).toBeNull()
    expect(screen.queryAllByTitle('合同.txt')).toHaveLength(1)
    expect(screen.getByRole('button', { name: '重新选择' })).toBeTruthy()
    fireEvent.click(screen.getByRole('button', { name: '重试' }))
    await waitFor(() => expect(screen.getAllByTitle('合同.txt')).toHaveLength(2))
    fireEvent.click(screen.getAllByTitle('合同.txt')[0]!)
    expect(await screen.findByText('甲目录重新授权后')).toBeTruthy()
    expect(screen.queryByText('仅甲目录可读')).toBeNull()
    expect(previews).toBe(2)
  })

  it.each(['文件', '目录'])('%s预览返回撤权后清除目录、卡片和预览，重试恢复原卡片', async kind => {
    const initial = linkedState()
    initial.projects[0]!.canvasMeta!.freeCards.push({
      id: 'private', kind: 'pulled', title: '私密目录', content: '私密路径', refFolderId: 'f0', refRelPath: ['私密目录'],
      color: '', x: 1, y: 1, createdAt: 1,
    })
    let attempts = 0
    send.mockImplementation(async (cmd, args) => {
      const { folderId } = args as { folderId: string }
      if (cmd === 'hub_target_resolve') return previewIdentity(args)
      if (cmd === 'hub_project_folder_entries') return listings(folderId)
      if (cmd === 'hub_project_folder_summary' || cmd === 'hub_project_file_preview') {
        attempts++
        throw { code: 'ACCESS_DENIED' }
      }
      return initial
    })
    render(shell('A'))
    fireEvent.click(await screen.findByTitle('项目甲'))
    const files = await screen.findAllByTitle('合同.txt')
    expect(screen.getByText('私密路径')).toBeTruthy()
    const target = kind === '文件' ? files[0]! : screen.getAllByLabelText('预览文件夹 项目文件')[0]!
    await act(async () => { fireEvent.click(target) })
    expect(attempts).toBe(1)
    expect(screen.queryByText('私密路径')).toBeNull()
    expect(screen.queryAllByTitle('合同.txt')).toHaveLength(1)
    expect(screen.getByRole('alert').textContent).toContain('访问权限')
    fireEvent.click(screen.getByRole('button', { name: '重试' }))
    expect(await screen.findByText('私密路径')).toBeTruthy()
    expect(screen.getAllByTitle('合同.txt')).toHaveLength(2)
  })
})

describe('文件与目录待办', () => {
  const scope = { spaceId: 'A', projectId: 'p1', folderId: 'f1' }
  const todo = { ...todoState().todos[0]!, projectId: 'p1', target: { ...scope, kind: 'file' as const, stableId: 'stable-1' } }
  const textPreview = { folderId: 'f1', relPath: ['合同.txt'], kind: 'text', name: '合同.txt', text: '合同内容',
    warnings: [], pages: [], rows: [], archiveEntries: [], sizeBytes: 10, ext: 'txt' }

  it.each(['file', 'folder'] as const)('%s 从 T 或右键绑定所选根，保存时包含期限和优先级，完成后徽标归零', async kind => {
    const original = linkedState()
    const relPath = kind === 'file' ? ['合同.txt'] : []
    const target = { ...scope, kind, stableId: 'stable-1' }
    const saved = { ...original, revision: 2, todos: [{ ...todo, target }] }
    const writes: unknown[] = []
    let queries = 0
    send.mockImplementation(async (cmd, args) => {
      const { folderId, query } = args as { folderId: string; query: { expectedRevision: number } }
      if (cmd === 'hub_project_folder_entries') return listings(folderId)
      if (cmd === 'hub_project_file_preview') return textPreview
      if (cmd === 'hub_target_resolve') return { ...target, revision: 1, relPath, catalogRevision: 'c0' }
      if (cmd === 'hub_todo_upsert') {
        writes.push(args)
        return writes.length === 1 ? saved : { ...saved, revision: 3, todos: [{ ...todo, target, completed: true }] }
      }
      if (cmd === 'hub_todo_targets') {
        queries++
        return { ...scope, revision: query.expectedRevision, catalogRevision: 'c1', unresolved: [],
          entries: [{ stableId: target.stableId, kind, relPath, openCount: query.expectedRevision === 2 ? 1 : 0, todoIds: ['t1'] }] }
      }
      return original
    })
    render(shell('A'))
    fireEvent.click(await screen.findByTitle('项目甲'))
    const files = await screen.findAllByTitle('合同.txt')
    if (kind === 'file') {
      fireEvent.click(files[1]!)
      fireEvent.keyDown(window, { key: 't' })
    } else {
      fireEvent.contextMenu(document.querySelector('[data-canvas-node-key="folder:f1"]')!)
      fireEvent.mouseEnter(screen.getByRole('menuitem', { name: /^待办/ }))
      fireEvent.click(screen.getByRole('menuitem', { name: /^加一件/ }))
    }
    fireEvent.change(await screen.findByLabelText('关联待办标题'), { target: { value: todo.title } })
    fireEvent.change(screen.getByLabelText('待办期限'), { target: { value: '2027-01-18' } })
    fireEvent.change(screen.getByLabelText('待办优先级'), { target: { value: 'urgent' } })
    fireEvent.click(screen.getByRole('button', { name: '保存关联待办' }))
    const badge = await screen.findByRole('button', { name: '查看 1 条未完成待办' })
    expect(badge.closest('[data-canvas-node-key]')?.getAttribute('data-canvas-node-key'))
      .toBe(kind === 'file' ? 'node:f1::合同.txt' : 'folder:f1')
    expect(queries).toBe(1)
    expect(send).toHaveBeenCalledWith('hub_target_resolve', { version: 1, session: 'A', query: {
      ...scope, kind, expectedRevision: 1, selector: { by: 'entry', relPath },
    } })
    expect(writes[0]).toMatchObject({ input: { title: todo.title, projectId: 'p1', dueDate: '2027-01-18',
      priority: 'urgent', target: { ...target, catalogRevision: 'c0' } }, guard: { expectedRevision: 1 } })
    expect(JSON.stringify(writes[0])).not.toContain('合同.txt')
    fireEvent.click(badge)
    fireEvent.click(screen.getByRole('button', { name: '完成关联待办 核对清单' }))
    await waitFor(() => expect(queries).toBe(2))
    expect(screen.queryByLabelText('查看 1 条未完成待办')).toBeNull()
    expect(writes[1]).toMatchObject({ input: { id: 't1', completed: true }, guard: { expectedRevision: 2 } })
  })


  it('同根主号和别名汇总两项，旧号定位仍复核已保存的稳定身份',async()=>{
    const data=linkedState()
    data.todos=[todo,{...todo,id:'t2',title:'主号待办',target:{...todo.target,stableId:'main'}}]
    const batch={...scope,revision:1,catalogRevision:'c1'}
    send.mockImplementation(async(cmd,args)=>{
      if(cmd==='hub_project_folder_entries')return listings((args as {folderId:string}).folderId)
      if(cmd==='hub_todo_targets')return {...batch,entries:[{stableId:'main',aliasIds:['stable-1'],kind:'file',
        relPath:['合同.txt'],todoIds:['t1','t2'],openCount:2}],unresolved:[]}
      if(cmd==='hub_target_resolve')return {...todo.target,...batch,currentStableId:'main',relPath:['合同.txt']}
      return data
    })
    render(shell('A'))
    fireEvent.click(await screen.findByRole('button',{name:/^待办\s*2$/}))
    const row=screen.getByText('核对清单').closest<HTMLElement>('[data-todo-row]')!
    fireEvent.click(within(row).getByRole('button',{name:'定位文件'}))
    await waitFor(()=>expect(document.activeElement?.closest('[data-canvas-node-key]')?.getAttribute('data-canvas-node-key')).toBe('node:f1::合同.txt'))
    expect(send).toHaveBeenCalledWith('hub_target_resolve',{session:'A',version:1,query:{
      ...scope,expectedRevision:1,kind:'file',selector:{by:'record',stableId:'stable-1'},
    }})
    fireEvent.click(screen.getByRole('button',{name:'查看 2 条未完成待办'}))
    expect(screen.getByLabelText('完成关联待办 核对清单')).toBeTruthy()
    expect(screen.getByLabelText('完成关联待办 主号待办')).toBeTruthy()
  })

  it('从待办按稳定 ID 展开改名后的祖先，聚焦同名目标，旧待办不猜来源', async () => {
    const original = linkedState()
    original.todos.push(todo, { ...todo, id: 'old', target: undefined })
    const relPath = ['归档', '合同新版.txt']
    const batch = { ...scope, revision: 1, catalogRevision: 'c1' }
    send.mockImplementation(async (cmd, args) => {
      const { folderId, relPath: path } = args as { folderId: string; relPath: string[] }
      if (cmd === 'hub_project_folder_entries') {
        if (folderId === 'f0') return listings(folderId, '合同新版.txt')
        const root = listings(folderId, '归档')
        return path.length === 0 ? { ...root, entries: [{ ...root.entries[0], kind: 'folder' }] }
          : { ...root, relPath: path, entries: [{ ...root.entries[0], relPath, name: '合同新版.txt' }] }
      }
      if (cmd === 'hub_target_resolve') return { ...todo.target, ...batch, relPath }
      if (cmd === 'hub_todo_targets') return { ...batch, entries: [
        { stableId: 'stable-1', kind: 'file', relPath, todoIds: ['t1'], openCount: 1 },
      ], unresolved: [] }
      return original
    })
    render(shell('A'))
    await screen.findByTitle('项目甲')
    fireEvent.click(screen.getByRole('button', { name: /^待办\s*2$/ }))
    const jump = screen.getAllByRole('button', { name: '定位文件' })
    expect(jump).toHaveLength(1)
    fireEvent.click(jump[0]!)
    await waitFor(() => expect(document.activeElement?.closest('[data-canvas-node-key]')?.getAttribute('data-canvas-node-key'))
      .toBe('node:f1::归档/合同新版.txt'))
    expect(screen.getAllByTitle('合同新版.txt')).toHaveLength(2)
    expect(send).toHaveBeenCalledWith('hub_target_resolve', { session: 'A', version: 1, query: {
      ...scope, expectedRevision: 1, kind: 'file', selector: { by: 'record', stableId: 'stable-1' },
    } })
    expect(send.mock.calls.filter(([cmd]) => cmd === 'hub_todo_targets')).toHaveLength(1)
  })

  it.each(['NOT_FOUND', 'AMBIGUOUS', 'ACCESS_DENIED'])('目标 %s 只允许显式选择同项目的新目标后重连', async code => {
    const original = linkedState()
    original.todos.push(todo)
    const replacement = { ...todo.target, folderId: 'f0', stableId: 'new-target' }
    const writes: unknown[] = []
    send.mockImplementation(async (cmd, args) => {
      const { folderId, query } = args as { folderId: string; query: { folderId: string; expectedRevision: number } }
      if (cmd === 'hub_project_folder_entries') return listings(folderId, folderId === 'f1' ? '不能泄露.txt' : '合同.txt')
      if (cmd === 'hub_todo_targets') {
        if (code === 'ACCESS_DENIED' && query.folderId === 'f1') throw { code, message: '/private/f1' }
        return { ...scope, folderId: query.folderId, revision: query.expectedRevision, catalogRevision: 'c1',
          entries: [], unresolved: [{ stableId: 'stable-1', kind: 'file', todoIds: ['t1'], code }] }
      }
      if (cmd === 'hub_target_resolve') return { ...replacement, catalogRevision: 'c2', revision: 1, relPath: ['合同.txt'] }
      if (cmd === 'hub_todo_upsert') {
        writes.push(args)
        return { ...original, revision: 2, todos: [{ ...todo, target: replacement }] }
      }
      return original
    })
    render(shell('A'))
    await screen.findByTitle('项目甲')
    fireEvent.click(screen.getByRole('button', { name: /^待办\s*1$/ }))
    fireEvent.click(screen.getByRole('button', { name: '定位文件' }))
    const reconnect = await screen.findByRole('button', { name: '重新关联' })
    if (code === 'ACCESS_DENIED') {
      expect(screen.queryByTitle('不能泄露.txt')).toBeNull()
      expect(screen.queryByText('/private/f1')).toBeNull()
    }
    fireEvent.click(reconnect)
    fireEvent.click(await screen.findByTitle('合同.txt'))
    const confirm = await screen.findByRole('button', { name: '确认重连' })
    expect(writes).toHaveLength(0)
    fireEvent.click(confirm)
    await waitFor(() => expect(writes).toHaveLength(1))
    expect(writes[0]).toMatchObject({ input: { id: 't1', projectId: 'p1', reconnectFrom: todo.target,
      target: { ...replacement, catalogRevision: 'c2' } }, guard: { expectedRevision: 1 } })
    expect(screen.queryByRole('button', { name: '确认重连' })).toBeNull()
  })


  it('英文长文件名绑定后收起预览并聚焦，晚到的旧批查不能覆盖刷新后的计数', async () => {
    const initial = linkedState()
    const name = 'Contract-' + 'Long'.repeat(46) + '.txt'
    const relPath = [name]
    const saved = { ...initial, revision: 2, todos: [todo] }
    const reply = { ...scope, revision: 2, catalogRevision: 'c2', unresolved: [], entries: [
      { stableId: 'stable-1', kind: 'file', relPath, todoIds: ['t1'], openCount: 1 },
    ] }
    let done!: () => void
    let calls = 0
    send.mockImplementation(async (cmd, args) => {
      const { folderId } = args as { folderId: string }
      if (cmd === 'hub_project_folder_entries') return listings(folderId, name)
      if (cmd === 'hub_project_file_preview') return { ...textPreview, name, relPath }
      if (cmd === 'hub_target_resolve') {
        const revision = (args as { query: { expectedRevision: number } }).query.expectedRevision
        return { ...todo.target, relPath, revision, catalogRevision: revision === 2 ? 'c2' : 'c0' }
      }
      if (cmd === 'hub_todo_upsert') return saved
      if (cmd === 'hub_todo_targets') {
        if (++calls === 1) return new Promise(resolve => { done = () => resolve({ ...reply, entries: [] }) })
        return reply
      }
      return initial
    })
    render(shell('A', 'A', 'organize', 'en'))
    fireEvent.click(await screen.findByTitle('项目甲'))
    fireEvent.click((await screen.findAllByTitle(name))[1]!)
    await screen.findByText('合同内容')
    fireEvent.keyDown(window, { key: 't' })
    fireEvent.change(await screen.findByLabelText('Linked todo title'), { target: { value: todo.title } })
    fireEvent.click(screen.getByRole('button', { name: 'Save linked todo' }))
    await waitFor(() => expect(document.activeElement?.getAttribute('title')).toBe(name))
    expect(screen.queryByText('合同内容')).toBeNull()
    fireEvent.click(screen.getAllByLabelText('Refresh')[1]!)
    await screen.findByRole('button', { name: 'View open todos (1)' })
    await act(async () => done())
    expect(screen.getAllByRole('button', { name: 'View open todos (1)' })).toHaveLength(1)
    expect(calls).toBe(2)
  })

  it.each(['STALE_REVISION', 'TRUNCATED'])('定位时 %s 不聚焦、不引导覆盖绑定，可刷新重试', async reason => {
    const original = linkedState()
    original.todos.push(todo)
    const relPath = ['合同.txt']
    const batch = { ...scope, revision: 1, catalogRevision: 'c1' }
    send.mockImplementation(async (cmd, args) => {
      const { folderId } = args as { folderId: string }
      if (cmd === 'hub_project_folder_entries') return reason === 'TRUNCATED' && folderId === 'f1'
        ? { ...listings(folderId, '不同文件.txt'), truncated: true } : listings(folderId)
      if (cmd === 'hub_target_resolve') return { ...todo.target, ...batch, relPath, catalogRevision: 'c2' }
      if (cmd === 'hub_todo_targets') return { ...batch, entries: [
        { stableId: 'stable-1', kind: 'file', relPath, todoIds: ['t1'], openCount: 1 },
      ], unresolved: [] }
      return original
    })
    render(shell('A'))
    await screen.findByTitle('项目甲')
    fireEvent.click(screen.getByRole('button', { name: /^待办\s*1$/ }))
    fireEvent.click(screen.getByRole('button', { name: '定位文件' }))
    await screen.findByRole('button', { name: '刷新后定位' })
    expect(screen.queryByRole('button', { name: '重新关联' })).toBeNull()
    expect(document.activeElement?.closest('[data-canvas-node-key]')).toBeNull()
    expect(send.mock.calls.some(([cmd]) => cmd === 'hub_todo_upsert')).toBe(false)
  })
  it('子目录载入后重新批查，旧位置的同名替代件不继承徽标或勾选入口', async () => {
    const original = linkedState()
    original.todos.push(todo)
    const folders = ['甲目录', '乙目录']
    let latest = '甲目录'
    let queries = 0
    let release!: () => void
    send.mockImplementation(async (cmd, args) => {
      const { folderId, relPath } = args as { folderId: string; relPath: string[] }
      if (cmd === 'hub_project_folder_entries') {
        const item = listings(folderId)
        if (folderId !== 'f1') return item
        if (!relPath.length) return { ...item, entries: folders.map(name => ({ ...item.entries[0], kind: 'folder', name, relPath: [name] })) }
        return { ...item, relPath, entries: [{ ...item.entries[0], relPath: [...relPath, '合同.txt'] }] }
      }
      if (cmd === 'hub_todo_targets') {
        queries++
        const result = { ...scope, revision: 1, catalogRevision: 'c' + queries, unresolved: [], entries: [
          { stableId: 'stable-1', kind: 'file', relPath: [latest, '合同.txt'], todoIds: ['t1'], openCount: 1 },
        ] }
        if (latest === '乙目录') return new Promise(resolve => { release = () => resolve(result) })
        return result
      }
      return original
    })
    render(shell('A'))
    fireEvent.click(await screen.findByTitle('项目甲'))
    fireEvent.click((await screen.findAllByTitle('甲目录')).find(el => el.closest('[data-canvas-node-key]'))!)
    const badge = await screen.findByLabelText('查看 1 条未完成待办')
    expect(badge.closest('[data-canvas-node-key]')?.getAttribute('data-canvas-node-key')).toBe('node:f1::甲目录/合同.txt')
    fireEvent.click(badge)
    expect(screen.getByLabelText('完成关联待办 核对清单')).toBeTruthy()
    latest = '乙目录'
    await act(async () => { fireEvent.click(screen.getAllByTitle('乙目录').find(el => el.closest('[data-canvas-node-key]'))!) })
    expect(screen.queryByLabelText('查看 1 条未完成待办')).toBeNull()
    expect(screen.queryByLabelText('完成关联待办 核对清单')).toBeNull()
    await act(async () => release())
    expect(screen.getByLabelText('查看 1 条未完成待办').closest('[data-canvas-node-key]')?.getAttribute('data-canvas-node-key'))
      .toBe('node:f1::乙目录/合同.txt')
    expect(queries).toBe(3)
  })

  it('逐层补读 200 项外的祖先和文件，最后按稳定 ID 核实一次', async () => {
    const original = linkedState()
    original.todos.push(todo)
    const relPath = ['远端目录', '远端合同.txt']
    const batch = { ...scope, revision: 1, catalogRevision: 'c1' }
    const includes: string[] = []
    send.mockImplementation(async (cmd, args) => {
      const { folderId, relPath: path, includeName } = args as { folderId: string; relPath: string[]; includeName?: string }
      if (cmd === 'hub_project_folder_entries') {
        if (folderId === 'f0') return listings(folderId, '远端合同.txt')
        const template = listings(folderId).entries[0]!
        const entries = Array.from({ length: 200 }, (_, i) => ({ ...template, name: '0-' + i, relPath: [...path, '0-' + i] }))
        if (includeName) {
          includes.push(includeName)
          entries.push({ ...template, kind: path.length ? 'file' : 'folder', name: includeName, relPath: [...path, includeName] })
        }
        return { ...listings(folderId), relPath: path, entries, totalCount: 203, truncated: true }
      }
      if (cmd === 'hub_target_resolve') return { ...todo.target, ...batch, relPath }
      if (cmd === 'hub_todo_targets') return { ...batch, entries: [
        { stableId: 'stable-1', kind: 'file', relPath, todoIds: ['t1'], openCount: 1 },
      ], unresolved: [] }
      return original
    })
    render(shell('A'))
    await screen.findByTitle('项目甲')
    fireEvent.click(screen.getByRole('button', { name: /^待办\s*1$/ }))
    fireEvent.click(screen.getByRole('button', { name: '定位文件' }))
    await waitFor(() => expect(document.activeElement?.closest('[data-canvas-node-key]')?.getAttribute('data-canvas-node-key'))
      .toBe('node:f1::远端目录/远端合同.txt'))
    expect(includes).toEqual(relPath)
    for (const cmd of ['hub_target_resolve', 'hub_todo_targets']) expect(send.mock.calls.filter(([c]) => c === cmd)).toHaveLength(1)
  })

  it.each(['save', 'batch', 'complete'])('其他窗口撤销绑定后 %s 返回旧修订，隐藏根和预览，必须刷新工作台', async mode => {
    const original = linkedState()
    if (mode !== 'save') original.todos.push(todo)
    let lastRead!: () => void
    send.mockImplementation(async (cmd, args) => {
      const { folderId } = args as { folderId: string }
      if (cmd === 'hub_project_folder_entries') return listings(folderId, folderId === 'f0' ? '普通.txt' : '合同.txt')
      if (cmd === 'hub_project_file_preview') return textPreview
      if (cmd === 'hub_target_resolve') return { ...todo.target, relPath: ['合同.txt'], revision: 1, catalogRevision: 'c1' }
      if (cmd === 'hub_todo_upsert') throw { code: 'STALE_REVISION' }
      if (cmd === 'hub_todo_targets' && mode === 'complete') return { ...scope, revision: 1, catalogRevision: 'c1',
        unresolved: [], entries: [{ stableId: 'stable-1', kind: 'file', relPath: ['合同.txt'], todoIds: ['t1'], openCount: 1 }] }
      if (cmd === 'hub_todo_targets') return new Promise((_, reject) => { lastRead = () => reject({ code: 'STALE_REVISION' }) })
      return original
    })
    render(shell('A'))
    fireEvent.click(await screen.findByTitle('项目甲'))
    fireEvent.click(await screen.findByTitle('合同.txt'))
    await screen.findByText('合同内容')
    if (mode === 'batch') {
      await act(async () => lastRead())
    } else if (mode === 'complete') {
      fireEvent.click(await screen.findByLabelText('查看 1 条未完成待办'))
      fireEvent.click(screen.getByLabelText('完成关联待办 核对清单'))
    } else {
      fireEvent.keyDown(window, { key: 't' })
      fireEvent.change(await screen.findByLabelText('关联待办标题'), { target: { value: '不要泄露原路径' } })
      fireEvent.change(screen.getByLabelText('待办期限'), { target: { value: '2027-01-12' } })
      fireEvent.change(screen.getByLabelText('待办优先级'), { target: { value: 'high' } })
      fireEvent.click(screen.getByRole('button', { name: '保存关联待办' }))
    }
    await screen.findByRole('button', { name: '刷新工作台' })
    expect(screen.queryByText('/private/f1')).toBeNull()
    expect(screen.queryByText('合同内容')).toBeNull()
    expect(screen.queryByTitle('合同.txt')).toBeNull()
    expect(screen.getByTitle('普通.txt')).toBeTruthy()
    expect(screen.queryByRole('button', { name: '重试' })).toBeNull()
    expect(screen.queryByRole('button', { name: '重新关联' })).toBeNull()
    if (mode === 'save') {
      expect((screen.getByLabelText('关联待办标题') as HTMLInputElement).value).toBe('不要泄露原路径')
      expect((screen.getByLabelText('待办期限') as HTMLInputElement).value).toBe('2027-01-12')
      expect((screen.getByLabelText('待办优先级') as HTMLSelectElement).value).toBe('high')
      expect((screen.getByRole('button', { name: '保存关联待办' }) as HTMLButtonElement).disabled).toBe(true)
      expect(screen.getByRole('form', { name: '关联待办' }).textContent).not.toContain('合同.txt')
      fireEvent.click(screen.getByRole('button', { name: '取消' }))
      expect(screen.queryByLabelText('关联待办标题')).toBeNull()
    }
  })
})

describe('其他窗口变更目录授权时保留独立输入', () => {
  const notify = () => { window.dispatchEvent(new Event('folderweave-hub-roots-changed')) }

  it('待办列表、子任务及重命名原地保留，变更已有任务仍按输入时的修订写入', async () => {
    const initial = todoState()
    initial.todos[0]!.kind = 'task'
    send.mockResolvedValueOnce(initial).mockResolvedValueOnce({ ...initial, revision: 4 })
      .mockRejectedValueOnce({ code: 'STALE_REVISION' })
    render(shell('A'))
    await screen.findByLabelText('快速添加待办')
    fireEvent.click(screen.getByRole('button', { name: /^待办\s*1$/ }))
    const next = screen.getByPlaceholderText(/添加待办/) as HTMLInputElement
    const sub = screen.getByPlaceholderText(/添加子任务/) as HTMLInputElement
    fireEvent.change(next, { target: { value: '下一件事' } })
    fireEvent.change(sub, { target: { value: '检查数量' } })
    sub.focus()
    await act(async () => { notify() })
    expect(screen.getByDisplayValue('下一件事')).toBe(next)
    expect(document.activeElement).toBe(sub)
    expect(screen.getByDisplayValue('检查数量')).toBe(sub)
    fireEvent.keyDown(sub, { key: 'Enter' })
    expect(send.mock.calls.at(-1)?.[1]).toMatchObject({ guard: { expectedRevision: 3 } })
    await screen.findByRole('button', { name: '刷新工作台' })
    expect(sub.value).toBe('检查数量')
  })

  it('重读失败保留快速待办和重试决策，确认重试仍使用原请求与原修订', async () => {
    send.mockResolvedValueOnce(state('A', 3)).mockRejectedValueOnce(new Error('ack lost'))
      .mockRejectedValueOnce({ code: 'ACCESS_DENIED' }).mockResolvedValueOnce(state('A', 5))
      .mockResolvedValueOnce(state('A', 5))
    render(shell('A'))
    const input = await addQuickTodo('未收到回执')
    await screen.findByRole('button', { name: '重试保存' })
    await act(async () => { notify() })
    expect(screen.getByDisplayValue('未收到回执')).toBe(input)
    expect(screen.getByRole('button', { name: '重试保存' })).toBeTruthy()
    await act(async () => { fireEvent.click(screen.getByText('重新加载')) })
    await act(async () => { fireEvent.click(screen.getByRole('button', { name: '重试保存' })) })
    expect(send.mock.calls[1]).toEqual(send.mock.calls[4])
    expect(input.value).toBe('')
  })

  it('通知切断旧关联，保留标题、日期、优先级和画布便笺，重新授权也不自动接回', async () => {
    const initial = linkedState()
    let revision = 1
    send.mockImplementation(async (cmd, args) => {
      if (cmd === 'hub_project_folder_entries') return listings((args as { folderId: string }).folderId, '原件密件.txt')
      if (cmd === 'hub_target_resolve') return { spaceId: 'A', projectId: 'p1', folderId: 'f0', kind: 'file',
        stableId: 'object', revision: 1, catalogRevision: 'c1', relPath: ['原件密件.txt'] }
      if (cmd === 'hub_project_file_preview') return new Promise(() => {})
      if (cmd === 'hub_project_canvas_meta_save') throw { code: 'STALE_REVISION' }
      return { ...initial, revision }
    })
    render(shell('A'))
    fireEvent.click(await screen.findByTitle('项目甲'))
    const note = screen.getByDisplayValue('原便笺')
    fireEvent.change(note, { target: { value: '便笺草稿' } })
    fireEvent.click((await screen.findAllByTitle('原件密件.txt'))[0]!)
    fireEvent.keyDown(window, { key: 't' })
    const title = await screen.findByLabelText('关联待办标题')
    fireEvent.change(title, { target: { value: '复核交付' } })
    fireEvent.change(screen.getByLabelText('待办期限'), { target: { value: '2027-04-19' } })
    fireEvent.change(screen.getByLabelText('待办优先级'), { target: { value: 'high' } })
    revision++
    await act(async () => { notify() })
    expect(screen.getByDisplayValue('复核交付')).toBe(title)
    expect(screen.getByDisplayValue('便笺草稿')).toBe(note)
    expect((screen.getByLabelText('待办期限') as HTMLInputElement).value).toBe('2027-04-19')
    expect((screen.getByLabelText('待办优先级') as HTMLSelectElement).value).toBe('high')
    expect((screen.getByRole('button', { name: '保存关联待办' }) as HTMLButtonElement).disabled).toBe(true)
    expect(screen.getByRole('form', { name: '关联待办' }).innerHTML).not.toContain('原件密件')
    // 首次抽屉和关联待办分别取证，通知后均不得重新按路径绑定。
    expect(send.mock.calls.filter(([cmd]) => cmd === 'hub_target_resolve')).toHaveLength(2)
    fireEvent.blur(note)
    expect(send.mock.calls.at(-1)?.[1]).toMatchObject({ guard: { expectedRevision: 1 } })
    await screen.findByRole('button', { name: '刷新工作台' })
  })
})

describe('待办详情', () => {
  async function taskList() {
    const data = todoState()
    data.todos[0] = { ...data.todos[0]!, kind:'task', progress:37, subtasks:[{id:'check',title:'核对原文',done:false}] }
    send.mockImplementation(async cmd => {
      if (cmd === 'hub_todo_detail') return {spaceId:'A',revision:3,todoId:'t1',history:[]}
      return data
    })
    render(shell('A'))
    await screen.findByLabelText('快速添加待办')
    fireEvent.click(screen.getByRole('button',{name:/^待办\s*1$/}))
    return (await screen.findByText('核对清单')).closest<HTMLElement>('[data-search-object]')!
  }

  it('空格在聚焦或悬停行查看详情，Esc 还原原行和快填草稿，编辑框和按钮不触发', async () => {
    const row = await taskList()
    const input = screen.getByPlaceholderText(/添加待办/)
    fireEvent.change(input,{target:{value:'其他草稿'}})
    fireEvent.mouseOver(row)
    for (const el of [input,row.querySelector('button')!]) {
      el.focus()
      fireEvent.keyDown(el,{key:' '})
      expect(screen.queryByRole('heading',{name:'任务详情'})).toBeNull()
    }
    expect(row.tabIndex).toBe(0)
    row.focus()
    fireEvent.keyDown(row,{key:' ',isComposing:true})
    expect(screen.queryByRole('heading',{name:'任务详情'})).toBeNull()
    for (const byHover of [false,true]) {
      if (byHover) { row.blur(); fireEvent.mouseOver(row) }
      fireEvent.keyDown(byHover ? window : row,{key:' '})
      await screen.findByRole('heading',{name:'任务详情'})
      fireEvent.keyDown(window,{key:'Escape'})
      await waitFor(()=>expect(document.activeElement).toBe(row))
      expect(screen.getByDisplayValue('其他草稿')).toBe(input)
    }
  })

  it('列表勾选子任务不修改任务手填进度', async () => {
    const row = await taskList()
    fireEvent.click(row.querySelector('input[type=checkbox]')!)
    await waitFor(()=>expect(send).toHaveBeenCalledWith('hub_todo_upsert',expect.objectContaining({
      input:{id:'t1',subtasks:[{id:'check',title:'核对原文',done:true}]},
    })))
  })
})

describe('任务升级与来源', () => {
  async function detail(alias=false) {
    const data = linkedState()
    data.contacts = [{id:'person-1',name:'王工',org:'甲',tags:[]},{id:'person-2',name:'王工',org:'乙',tags:[]}]
    data.todos = [{...todoState().todos[0]!,projectId:'p1',subtasks:[{id:'s1',title:'验收',done:true}]}]
    if(alias) data.todos[0]!.attachments=[{spaceId:'A',projectId:'p1',folderId:'f1',stableId:'old',kind:'file'}]
    send.mockImplementation(async (cmd,args) => {
      if (cmd === 'hub_todo_detail') return {spaceId:'A',revision:data.revision,todoId:'t1',history:[
        {revision:1,at:1700000000000,reason:'todo.updated',subtaskChanges:[{id:'s1',action:'completed'}]},
      ]}
      if (cmd === 'hub_project_folder_entries') return listings('f1')
      if (cmd === 'hub_target_resolve') {
        const selector=(args as {query:{selector:{stableId?:string}}}).query.selector
        return {...previewIdentity(args),revision:data.revision,relPath:['合同.txt'],
          ...(selector.stableId==='old'?{stableId:'old',currentStableId:'file-f1'}:{})}
      }
      if (cmd === 'hub_todo_upsert') {
        const {input} = args as {input:object}
        data.todos = [{...data.todos[0]!,...input}]
        data.revision++
      }
      return structuredClone(data)
    })
    render(shell('A'))
    await screen.findByLabelText('快速添加待办')
    fireEvent.click(screen.getByRole('button',{name:/^待办\s*1$/}))
    fireEvent.click(await screen.findByRole('button',{name:'查看详情 核对清单'}))
    return data
  }

  it.each([false,true])('标题改回原值后切换任务完成状态，显示新进度且无过期草稿（原完成 %s）',async completed=>{
    const data=todoState()
    const todo=data.todos[0]!
    Object.assign(todo,{kind:'task',completed,progress:completed?100:37})
    send.mockImplementation(async(cmd,args)=>{
      if(cmd==='hub_todo_detail') return {spaceId:'A',revision:data.revision,todoId:todo.id,history:[]}
      if(cmd==='hub_todo_upsert') {
        const {input} = args as {input:{completed:boolean}}
        todo.completed=input.completed
        todo.progress=input.completed?100:0
        data.revision++
      }
      return structuredClone(data)
    })
    render(shell('A'))
    await screen.findByLabelText('快速添加待办')
    fireEvent.click(screen.getByRole('button',{name:/^待办(\s*1)?$/}))
    if(completed) fireEvent.click(screen.getByRole('heading',{name:'已完成'}))
    fireEvent.click(screen.getByRole('button',{name:'查看详情 核对清单'}))
    const page=within(screen.getByRole('heading',{name:'任务详情'}).closest('section')!)
    const title=page.getByLabelText('标题')
    fireEvent.change(title,{target:{value:'临时标题'}})
    fireEvent.change(title,{target:{value:'核对清单'}})
    fireEvent.click(page.getByRole('button',{name:completed?'重新打开':'标为完成'}))
    const next=await page.findByRole('button',{name:completed?'标为完成':'重新打开'})
    expect((page.getByLabelText('进度 (%)') as HTMLInputElement).value).toBe(completed?'0':'100')
    expect(page.queryByText(/工作台已变化/)).toBeNull()
    expect(page.queryByRole('button',{name:'放弃更改'})).toBeNull()
    expect((next as HTMLButtonElement).disabled).toBe(false)
    expect(send).toHaveBeenCalledWith('hub_todo_upsert',expect.objectContaining({input:{id:'t1',completed:!completed}}))
  })

  it('附件已有同根旧号时不能再选入主号',async()=>{
    await detail(true)
    await screen.findByRole('button',{name:/定位附件 .*合同.txt/})
    fireEvent.click(screen.getByRole('button',{name:'添加附件'}))
    fireEvent.change(screen.getByLabelText('附件目录'),{target:{value:'f1'}})
    fireEvent.click(await screen.findByRole('button',{name:'合同.txt'}))
    await screen.findByText('该附件已关联。')
    expect(screen.queryByRole('button',{name:'确认关联'})).toBeNull()
  })

  it('选中后换同名件，确认时只按旧号核实，拒绝关联替换件',async()=>{
    await detail()
    fireEvent.click(screen.getByRole('button',{name:'添加附件'}))
    fireEvent.change(screen.getByLabelText('附件目录'),{target:{value:'f1'}})
    fireEvent.click(await screen.findByRole('button',{name:'合同.txt'}))
    const button=await screen.findByRole('button',{name:'确认关联'})
    send.mockImplementationOnce(async(cmd,args)=>({...previewIdentity(args),stableId:'replacement',relPath:['合同.txt']}))
    fireEvent.click(button)
    await screen.findByText('文件已变化或不可用，请重新选择。')
    expect(send).toHaveBeenLastCalledWith('hub_target_resolve',{session:'A',version:1,query:{
      spaceId:'A',projectId:'p1',folderId:'f1',kind:'file',expectedRevision:1,selector:{by:'record',stableId:'file-f1'},
    }})
    expect(send.mock.calls.some(([cmd])=>cmd==='hub_todo_upsert')).toBe(false)
  })

  it('选中同名目录的第二个文件，关联经核实的身份，撤权立即清除当前名称',async()=>{
    const data=await detail()
    fireEvent.click(await screen.findByRole('button',{name:'添加附件'}))
    fireEvent.change(screen.getByLabelText('附件目录'),{target:{value:'f1'}})
    fireEvent.click(await screen.findByRole('button',{name:'合同.txt'}))
    expect(send.mock.calls.some(([cmd])=>cmd==='hub_todo_upsert')).toBe(false)
    fireEvent.click(await screen.findByRole('button',{name:'确认关联'}))
    await waitFor(()=>expect(send).toHaveBeenCalledWith('hub_todo_upsert',expect.objectContaining({
      input:{id:'t1',attachments:[{spaceId:'A',projectId:'p1',folderId:'f1',stableId:'file-f1',catalogRevision:'c1',kind:'file'}]},
    })))
    await screen.findByRole('button',{name:/定位附件 .*合同.txt/})
    data.projects[0]!.folders=[]
    await act(async()=>{window.dispatchEvent(new Event('folderweave-hub-roots-changed'))})
    expect(screen.queryByText(/合同.txt/)).toBeNull()
    expect(screen.queryByText(/private/)).toBeNull()
    expect(screen.getByText('附件暂不可用')).toBeTruthy()
  })

  it('完成后原筛选不再显示该条，Esc 回到当前列表而非隐藏项',async()=>{
    await detail()
    fireEvent.click(screen.getByRole('button',{name:'标为完成'}))
    await screen.findByRole('button',{name:'重新打开'})
    fireEvent.keyDown(window,{key:'Escape'})
    expect(document.activeElement?.classList.contains('hub-main-frame')).toBe(true)
    expect(screen.queryByRole('button',{name:'查看详情 核对清单'})).toBeNull()
    expect(screen.getByText('0 项进行中')).toBeTruthy()
  })

  it('确认关联时授权修订过期，立即撤下旧目录和附件，不允许再次确认',async()=>{
    await detail()
    fireEvent.click(screen.getByRole('button',{name:'添加附件'}))
    fireEvent.change(screen.getByLabelText('附件目录'),{target:{value:'f1'}})
    fireEvent.click(await screen.findByRole('button',{name:'合同.txt'}))
    const confirm=await screen.findByRole('button',{name:'确认关联'})
    const fallback=send.getMockImplementation()!
    send.mockImplementation(async(cmd,args)=>{
      if(cmd==='hub_todo_upsert') throw {code:'STALE_REVISION'}
      return fallback(cmd,args)
    })
    fireEvent.click(confirm)
    await screen.findByRole('button',{name:'刷新工作台'})
    expect(screen.queryByRole('button',{name:'确认关联'})).toBeNull()
    expect(screen.queryByLabelText('附件目录')).toBeNull()
    expect(screen.queryByText(/合同.txt/)).toBeNull()
  })

  it('切换附件目录后迟到的核实结果不能关联或在切换后显示',async()=>{
    await detail()
    fireEvent.click(screen.getByRole('button',{name:'添加附件'}))
    const root=screen.getByLabelText('附件目录')
    fireEvent.change(root,{target:{value:'f1'}})
    const file=await screen.findByRole('button',{name:'合同.txt'})
    let finish!:()=>void
    send.mockImplementationOnce((cmd,args)=>new Promise(resolve=>{
      finish=()=>resolve({...previewIdentity(args),relPath:['合同.txt']})
    })).mockResolvedValueOnce(listings('f0','新目录.txt'))
    fireEvent.click(file)
    fireEvent.change(root,{target:{value:'f0'}})
    await screen.findByRole('button',{name:'新目录.txt'})
    await act(async()=>finish())
    expect(screen.queryByRole('button',{name:'确认关联'})).toBeNull()
    expect(screen.queryByText(/合同.txt/)).toBeNull()
  })

  it('从详情读取子项历史，校验起止日，按联系人编号原位升级任务',async()=>{
    await detail()
    await screen.findByText('完成子待办 · 验收')
    expect(send).toHaveBeenCalledWith('hub_todo_detail',{session:'A',version:1,query:{spaceId:'A',todoId:'t1',expectedRevision:1}})
    const page=within(screen.getByRole('heading',{name:'待办详情'}).closest('section')!)
    const field=(name:string,value:string)=>fireEvent.change(page.getByLabelText(name),{target:{value}})
    field('开始日期','2028-03-01');field('截止日期','2028-02-29')
    const save=screen.getByRole('button',{name:'保存更改'}) as HTMLButtonElement
    expect(save.disabled).toBe(true)
    field('开始日期','2028-02-01');field('负责人','person-2');field('优先级','high')
    fireEvent.click(screen.getByRole('button',{name:'升级为任务'}))
    field('权重','3');field('进度 (%)','37')
    fireEvent.click(save)
    await screen.findByRole('heading',{name:'任务详情'})
    expect(send).toHaveBeenCalledWith('hub_todo_upsert',expect.objectContaining({
      input:{id:'t1',startDate:'2028-02-01',dueDate:'2028-02-29',kind:'task',progress:37,weight:3,assigneeContactId:'person-2',priority:'high'},
    }))
  })
})

it('便签失焦保存与转待办共用一次写入回执，转化使用新修订并可回到便签',async()=>{
  const data=state('A',1)
  const note={id:'n',content:'原笔记',color:'yellow' as const,pinned:true,updatedAt:1,createdAt:1,convertedTodoId:null as string|null}
  data.notes=[note]
  let saved!:()=>void
  send.mockImplementation(async(cmd,args)=>{
    if(cmd==='hub_note_upsert') {
      await new Promise<void>(resolve=>{saved=resolve})
      note.content='修改后转待办'
      data.revision=2
    }
    if(cmd==='hub_note_to_todo') {
      note.convertedTodoId='t1'
      data.todos=[{...todoState().todos[0]!,sourceNoteId:'n',title:note.content}]
      data.revision=3
    }
    if(cmd==='hub_todo_detail')return {spaceId:'A',revision:3,todoId:'t1',history:[]}
    return structuredClone(data)
  })
  render(shell('A'))
  const input=await screen.findByDisplayValue('原笔记')
  fireEvent.focus(input)
  fireEvent.change(input,{target:{value:'修改后转待办'}})
  fireEvent.blur(input)
  fireEvent.click(screen.getByTitle('转成待办'))
  const calls=()=>send.mock.calls.filter(([cmd])=>cmd==='hub_note_upsert')
  expect(calls()).toHaveLength(1)
  await act(async()=>saved())
  await waitFor(()=>expect(send).toHaveBeenCalledWith('hub_note_to_todo',expect.objectContaining({
    guard:{spaceId:'A',expectedRevision:2,operationId:expect.any(String)},
  })))
  fireEvent.click(screen.getByRole('button',{name:'已转待办'}))
  fireEvent.click(await screen.findByRole('button',{name:'查看来源便签'}))
  await waitFor(()=>expect(document.activeElement?.getAttribute('data-search-object')).toBe('n'))
})

describe('旧档任务进度',()=>{
  it.each([
    {completed:false,progress:100,shown:0,manual:false},
    {completed:true,progress:35,shown:100,manual:false},
    {completed:false,progress:100,shown:0,manual:true},
  ])('升级时以完成状态为准，只有手填进度才改变计数 %j',async({completed,progress,shown,manual})=>{
    const data=todoState()
    const todo=data.todos[0]!
    Object.assign(todo,{completed,progress})
    send.mockImplementation(async(cmd,args)=>{
      if(cmd==='hub_todo_detail')return {spaceId:'A',revision:data.revision,todoId:'t1',history:[]}
      if(cmd==='hub_todo_upsert'){
        const {input} = args as {input:{progress?:number}}
        Object.assign(todo,input)
        if(input.progress!==undefined) todo.completed=input.progress===100
        data.revision++
      }
      return structuredClone(data)
    })
    render(shell('A'))
    await screen.findByLabelText('快速添加待办')
    fireEvent.click(screen.getByRole('button',{name:/^待办(\s*1)?$/}))
    if(completed) fireEvent.click(screen.getByRole('heading',{name:'已完成'}))
    fireEvent.click(screen.getByRole('button',{name:'查看详情 核对清单'}))
    fireEvent.click(screen.getByRole('button',{name:'升级为任务'}))
    const field=screen.getByLabelText('进度 (%)') as HTMLInputElement
    expect(field.value).toBe(String(shown))
    if(manual) fireEvent.change(field,{target:{value:'100'}})
    fireEvent.click(screen.getByRole('button',{name:'保存更改'}))
    await screen.findByRole('heading',{name:'任务详情'})
    expect(send).toHaveBeenCalledWith('hub_todo_upsert',expect.objectContaining({
      input:{id:'t1',kind:'task',weight:1,...(manual?{progress:100,completed:true}:{})},
    }))
    fireEvent.keyDown(window,{key:'Escape'})
    expect(screen.getByText((completed || manual?'0':'1')+' 项进行中')).toBeTruthy()
    if(manual) fireEvent.click(screen.getByRole('heading',{name:'已完成'}))
    expect((screen.getByRole('slider') as HTMLInputElement).value).toBe(String(manual?100:shown))
  })
})

describe('便签写入保持编辑时修订',()=>{
  const note = {id:'n',content:'原便签',color:'yellow' as const,pinned:true,updatedAt:1,createdAt:1,convertedTodoId:null}
  it.each(['外窗删除','外窗修改','后台刷新后修改'])('%s 拒绝旧稿及转换，保留输入',async scenario=>{
    const data=state('A',3)
    data.notes=[{...note}]
    send.mockImplementation(async cmd=>{
      if(cmd==='hub_note_upsert') throw {code:'STALE_REVISION'}
      return structuredClone(data)
    })
    render(shell('A'))
    const text=await screen.findByDisplayValue('原便签')
    fireEvent.focus(text)
    fireEvent.change(text,{target:{value:'我的输入'}})
    data.revision=4
    data.notes=scenario==='外窗删除'?[]:[{...note,content:'其他人修改',updatedAt:2}]
    if(scenario==='后台刷新后修改') await act(async()=>{window.dispatchEvent(new Event('folderweave-hub-inbox-changed'))})
    fireEvent.blur(text)
    fireEvent.click(screen.getByTitle('转成待办'))
    await waitFor(()=>expect(send).toHaveBeenCalledWith('hub_note_upsert',expect.objectContaining({
      input:{id:'n',content:'我的输入'},guard:{spaceId:'A',expectedRevision:3,operationId:expect.any(String)},
    })))
    await screen.findByRole('button',{name:'刷新工作台'})
    expect(send.mock.calls.filter(([cmd])=>cmd==='hub_note_upsert')).toHaveLength(1)
    expect(send.mock.calls.some(([cmd])=>cmd==='hub_note_to_todo')).toBe(false)
    expect(screen.getByDisplayValue('我的输入')).toBeTruthy()
  })

  it('删除便签用当前修订，回执不明重试不创建新操作',async()=>{
    const data=state('A',5)
    data.notes=[{...note}]
    send.mockResolvedValueOnce(data).mockRejectedValueOnce(new Error('lost')).mockResolvedValueOnce(state('A',6))
    render(shell('A'))
    fireEvent.click(await screen.findByRole('button',{name:'删除便签'}))
    fireEvent.click(await screen.findByRole('button',{name:'重试保存'}))
    await waitFor(()=>expect(screen.queryByDisplayValue('原便签')).toBeNull())
    expect(send.mock.calls[1]).toEqual(['hub_note_delete',{version:1,session:'A',noteId:'n',
      guard:{spaceId:'A',expectedRevision:5,operationId:expect.any(String)}}])
    expect(send.mock.calls[2]).toEqual(send.mock.calls[1])
  })

  it('后台同步删除正在编辑的便签后仅保留可复制文本，不能转为待办或复活',async()=>{
    const data=state('A',3)
    data.notes=[{...note}]
    send.mockImplementation(async()=>structuredClone(data))
    render(shell('A'))
    const text=await screen.findByDisplayValue('原便签')
    fireEvent.focus(text)
    fireEvent.change(text,{target:{value:'只保留用户输入'}})
    data.notes=[]
    data.revision=4
    await act(async()=>{window.dispatchEvent(new Event('folderweave-hub-inbox-changed'))})
    expect(screen.getByDisplayValue('只保留用户输入')).toBeTruthy()
    expect(screen.queryByTitle('转成待办')).toBeNull()
    expect(send.mock.calls.every(([cmd])=>cmd==='hub_state_read')).toBe(true)
  })
})
