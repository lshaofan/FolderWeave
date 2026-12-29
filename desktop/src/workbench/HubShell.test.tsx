// @vitest-environment jsdom
import { cleanup, fireEvent, render, screen, waitFor, within } from '@testing-library/react'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { invoke } from '@tauri-apps/api/core'
import { App } from '../App'
import { createDefaultHubState, type HubState } from '../bridge/hub'

vi.mock('@tauri-apps/api/core', () => ({ invoke: vi.fn() }))
const invokeMock = vi.mocked(invoke)

const hubHost = async () => ({
  protocol: 1 as const,
  version: '0.1.0-alpha.1',
  capabilities: [
    'sample',
    'workspace',
    'folder',
    'layout',
    'project',
    'organization',
    'spaceFile',
    'catalog',
    'metadata',
    'rename',
    'hub',
  ],
})

const workspaceFixture = {
  session: 'hub-session-1',
  activeId: 'space-1',
  mode: 'organize' as const,
  spaces: [{ id: 'space-1', name: '默认工作空间' }],
}

let mockState: HubState

beforeEach(() => {
  localStorage.clear()
  mockState = createDefaultHubState('space-1')
  invokeMock.mockReset()
  invokeMock.mockImplementation(async (cmd, rawArgs) => {
    const args = (rawArgs ?? {}) as Record<string, unknown>
    switch (cmd) {
      case 'workspace_current':
        return workspaceFixture
      case 'window_initial':
      case 'space_file_pending':
        return null
      case 'hub_state_read':
        return structuredClone(mockState)
      case 'hub_project_create': {
        const input = args.input as { name: string; notes?: string; department?: string; code?: string }
        const now = Math.floor(Date.now() / 1000)
        mockState.projects.push({
          id: `proj-${mockState.projects.length + 1}`,
          name: input.name,
          notes: input.notes ?? '',
          department: input.department ?? '',
          code: input.code ?? '',
          projectType: '日常工作',
          stageId: 'stage-plan',
          progress: 25,
          manualProgress: false,
          startDate: null,
          dueDate: null,
          members: [],
          folders: [],
          inboxItems: [],
          pinned: false,
          lastOpenedAt: now,
          updatedAt: now,
          createdAt: now,
        })
        return structuredClone(mockState)
      }
      case 'hub_project_touch':
        return structuredClone(mockState)
      case 'hub_note_upsert': {
        const input = args.input as { id?: string; content: string; color?: 'yellow' | 'blue' | 'mint' | 'pink'; pinned?: boolean }
        const now = Math.floor(Date.now() / 1000)
        const existing = input.id ? mockState.notes.find((n) => n.id === input.id) : undefined
        if (existing) {
          existing.content = input.content
          if (input.color) existing.color = input.color
          if (typeof input.pinned === 'boolean') existing.pinned = input.pinned
          existing.updatedAt = now
        } else {
          mockState.notes.unshift({
            id: `note-${mockState.notes.length + 1}`,
            content: input.content,
            color: input.color ?? 'yellow',
            pinned: input.pinned ?? false,
            convertedTodoId: null,
            createdAt: now,
            updatedAt: now,
          })
        }
        return structuredClone(mockState)
      }
      case 'hub_note_to_todo': {
        const noteId = args.noteId as string
        const note = mockState.notes.find((n) => n.id === noteId)
        const now = Math.floor(Date.now() / 1000)
        const todoId = `todo-${mockState.todos.length + 1}`
        if (note) {
          note.convertedTodoId = todoId
          mockState.todos.unshift({
            id: todoId,
            title: note.content.trim() || '便签待办',
            completed: false,
            dueDate: null,
            projectId: null,
            priority: 'medium',
            tags: [],
            kind: 'todo',
            progress: 0,
            subtasks: [],
            sourceNoteId: noteId,
            completedAt: null,
            createdAt: now,
            updatedAt: now,
          })
        }
        return structuredClone(mockState)
      }
      case 'hub_seed_samples': {
        const now = Math.floor(Date.now() / 1000)
        if (mockState.knowledgePages.length === 0) {
          mockState.knowledgePages.push({
            id: 'kb-sample-1',
            parentId: null,
            title: '开始使用织档知识库',
            icon: '📘',
            cover: null,
            content: '# 开始使用\n\n- [ ] 试试记录一条经验',
            favorite: false,
            trashedAt: null,
            versions: [],
            createdAt: now,
            updatedAt: now,
          })
        }
        if (mockState.libraryItems.length === 0) {
          mockState.libraryItems.push({
            id: 'lib-sample-1',
            title: '示例：项目说明模板',
            typeId: 'type-templates',
            subcategory: '其他',
            date: '2026-01-01',
            sourceOrg: '',
            region: '',
            code: '',
            validity: 'unverified',
            tags: ['示例'],
            notes: '',
            storageMode: 'reference',
            attachedFileName: null,
            projectIds: [],
            createdAt: now,
            updatedAt: now,
          })
        }
        return structuredClone(mockState)
      }
      case 'hub_package_import':
        throw { code: 'NOT_A_PACKAGE' }
      case 'hub_prefs_save':
        mockState.prefs = args.prefs as HubState['prefs']
        return structuredClone(mockState)
      default:
        return structuredClone(mockState)
    }
  })
})

afterEach(() => {
  cleanup()
})

describe('HubShell', () => {
  it('renders persistent sidebar and Workbench without excluded cloud/ad modules', async () => {
    render(<App language="zh" connect={hubHost} />)

    expect(await screen.findByText('进行中项目')).toBeTruthy()
    expect(screen.getByText('需要关注')).toBeTruthy()
    expect(screen.getByText('已绑定目录')).toBeTruthy()
    expect(screen.getByText('本周待办')).toBeTruthy()
    expect(screen.getByText('最近项目')).toBeTruthy()
    expect(screen.getByText('工作区')).toBeTruthy()
    expect(screen.getByText('资料沉淀')).toBeTruthy()
    expect(screen.queryByText(/农历|节假日|假期中/)).toBeNull()

    // 不展示云服务和广告入口
    expect(screen.queryByText(/注册登录/)).toBeNull()
    expect(screen.queryByText(/专业版/)).toBeNull()
    expect(screen.queryByText('附近同事')).toBeNull()
    expect(screen.queryByText('智能体')).toBeNull()
    fireEvent.click(screen.getByRole('button', { name: '通讯录' }))
    expect(await screen.findByText('暂无联系人')).toBeTruthy()
    expect(screen.queryByText(/注册登录|云端同步|附近同事/)).toBeNull()
  })

  it('creates an unbound project without a folder and shows mandatory modules + folder link options', async () => {
    render(<App language="zh" connect={hubHost} />)
    await screen.findByText('进行中项目')

    // Click primary "+ 新建项目" button in Workbench
    const createButtons = screen.getAllByRole('button', { name: /新建项目/ })
    fireEvent.click(createButtons[createButtons.length - 1]!)

    const nameInput = await screen.findByPlaceholderText('项目名称')
    fireEvent.change(nameInput, { target: { value: '测试项目（无目录）' } })
    fireEvent.click(screen.getByRole('button', { name: /创建项目/ }))

    // Enters Project Canvas by default with outline + mandatory cards + unbound folder buttons
    expect(await screen.findByText('关联项目文件夹')).toBeTruthy()
    expect(screen.getByText(/或者新建一个项目文件夹/)).toBeTruthy()
    expect(screen.getByRole('button', { name: '导图画布' }).getAttribute('aria-pressed')).toBe('true')
    expect(screen.getAllByText('项目信息').length).toBeGreaterThanOrEqual(2)
    expect(screen.getAllByText('人员').length).toBeGreaterThanOrEqual(2)
    expect(screen.getAllByText('收集箱').length).toBeGreaterThanOrEqual(2)
    // Appears in left sidebar "最近项目"
    expect(screen.getAllByText('测试项目（无目录）').length).toBeGreaterThanOrEqual(2)
  })

  it('navigates across Projects 4 views, Todos 2 views, Knowledge/Library opt-in samples, and strict package error in Settings', async () => {
    render(<App language="zh" connect={hubHost} />)
    await screen.findByText('进行中项目')

    // Projects -> 4 views
    fireEvent.click(screen.getByRole('button', { name: /^项目/ }))
    expect(await screen.findByRole('button', { name: '看板' })).toBeTruthy()
    fireEvent.click(screen.getByRole('button', { name: '看板' }))
    expect(screen.getByText('管理阶段…')).toBeTruthy()

    // Todos -> List + Calendar
    fireEvent.click(screen.getByRole('button', { name: /^待办/ }))
    expect(await screen.findByPlaceholderText(/添加待办/)).toBeTruthy()
    fireEvent.click(screen.getByText('日历'))
    expect(await screen.findByText('项目截止')).toBeTruthy()

    // Knowledge -> clean empty state + explicit opt-in sample
    fireEvent.click(screen.getByRole('button', { name: /^知识库/ }))
    const seedKb = await screen.findByRole('button', { name: '加载入门示例' })
    fireEvent.click(seedKb)
    expect((await screen.findAllByText('开始使用织档知识库')).length).toBeGreaterThanOrEqual(1)

    // Library -> already seeded by opt-in sample
    fireEvent.click(screen.getByRole('button', { name: /^资料库/ }))
    expect((await screen.findAllByText('示例：项目说明模板')).length).toBeGreaterThanOrEqual(1)

    // Settings -> Data & Backup (auto-backup OFF) + Import/Export strict NOT_A_PACKAGE alert
    fireEvent.click(screen.getByRole('button', { name: '设置' }))
    fireEvent.click(await screen.findByRole('button', { name: '导入 / 导出' }))
    fireEvent.click(await screen.findByRole('button', { name: '选择数据包…' }))
    await waitFor(() => {
      const alert = screen.getByRole('alert')
      expect(alert.textContent).toContain('folderweave-package.json')
    })

    // Command Palette via Cmd+K
    fireEvent.keyDown(window, { key: 'k', metaKey: true })
    expect(await screen.findByPlaceholderText(/搜索项目/)).toBeTruthy()
  })

  it('toggles HubCommandPalette open and closed on repeated Cmd+K without opening legacy SearchPage', async () => {
    const hostWithSearch = async () => {
      const base = await hubHost()
      return { ...base, capabilities: [...base.capabilities, 'search'] }
    }
    render(<App language="zh" connect={hostWithSearch} />)
    await screen.findByText('进行中项目')

    // First Cmd+K opens HubCommandPalette and must NOT activate legacy SearchPage
    fireEvent.keyDown(window, { key: 'k', metaKey: true })
    expect(await screen.findByRole('dialog', { name: '命令面板' })).toBeTruthy()
    expect(document.querySelector('main.window')).toBeNull()

    // Second Cmd+K closes HubCommandPalette and still must NOT open legacy SearchPage
    fireEvent.keyDown(window, { key: 'k', metaKey: true })
    await waitFor(() => {
      expect(screen.queryByRole('dialog', { name: '命令面板' })).toBeNull()
    })
    expect(document.querySelector('main.window')).toBeNull()
  })

  it('keeps NewProjectModal open with error when creation fails and shows alert instead of success on backup failure', async () => {
    const baseImpl = invokeMock.getMockImplementation()!
    invokeMock.mockImplementation(async (cmd, rawArgs) => {
      if (cmd === 'hub_project_create') throw { code: 'READ_ONLY' }
      if (cmd === 'hub_backup_create') throw { code: 'BACKUP_FAILED' }
      return baseImpl(cmd, rawArgs)
    })

    render(<App language="zh" connect={hubHost} />)
    await screen.findByText('进行中项目')

    // New project failure keeps modal open and shows READ_ONLY error
    const createButtons = screen.getAllByRole('button', { name: /新建项目/ })
    fireEvent.click(createButtons[createButtons.length - 1]!)
    const nameInput = await screen.findByPlaceholderText('项目名称')
    fireEvent.change(nameInput, { target: { value: '保留输入的项目' } })
    fireEvent.click(screen.getByRole('button', { name: /创建项目/ }))

    await waitFor(() => {
      const alerts = screen.getAllByRole('alert')
      expect(alerts.some((a) => a.textContent?.includes('只读模式'))).toBe(true)
    })
    expect((screen.getByPlaceholderText('项目名称') as HTMLInputElement).value).toBe('保留输入的项目')
    fireEvent.click(screen.getByRole('button', { name: '取消' }))

    // Backup failure shows error alert instead of green success notice
    fireEvent.click(screen.getByRole('button', { name: '设置' }))
    fireEvent.click(await screen.findByRole('button', { name: '数据与备份' }))
    fireEvent.click(await screen.findByRole('button', { name: '立即备份' }))

    await waitFor(() => {
      expect(screen.queryByText('已完成本地备份。')).toBeNull()
      const alerts = screen.getAllByRole('alert')
      expect(alerts.some((a) => a.textContent?.includes('创建本地备份失败'))).toBe(true)
    })
  })

  it('keeps quick todo draft across notes route switch, avoids autofocusing pre-existing empty notes, and keeps newly created note visible even with 3 pinned notes', async () => {
    mockState.notes = [
      { id: 'n-empty', content: '', color: 'yellow', pinned: false, convertedTodoId: null, createdAt: 1, updatedAt: 10 },
      { id: 'n-p1', content: '置顶便笺一', color: 'mint', pinned: true, convertedTodoId: null, createdAt: 2, updatedAt: 9 },
      { id: 'n-p2', content: '置顶便笺二', color: 'blue', pinned: true, convertedTodoId: null, createdAt: 3, updatedAt: 8 },
      { id: 'n-p3', content: '置顶便笺三', color: 'pink', pinned: true, convertedTodoId: null, createdAt: 4, updatedAt: 7 },
    ]
    render(<App language="zh" connect={hubHost} />)
    await screen.findByText('进行中项目')

    // 1. Pre-existing empty note must NOT steal focus on mount, so global shortcut 'c' works
    expect(document.activeElement?.tagName).not.toBe('TEXTAREA')
    fireEvent.keyDown(window, { key: 'c' })
    expect(await screen.findByPlaceholderText('项目名称')).toBeTruthy()
    fireEvent.click(screen.getByRole('button', { name: '取消' }))
    await waitFor(() => expect(screen.queryByPlaceholderText('项目名称')).toBeNull())

    // 2. Quick todo draft survives navigating to Notes and back to Workbench
    const quickInput = screen.getByLabelText('快速添加待办') as HTMLInputElement
    fireEvent.change(quickInput, { target: { value: '切页保留的草稿' } })
    fireEvent.click(screen.getByRole('button', { name: /^便签/ }))
    await screen.findByRole('heading', { name: '速记便笺' })
    fireEvent.click(screen.getByRole('button', { name: '工作台' }))
    expect((await screen.findByLabelText('快速添加待办') as HTMLInputElement).value).toBe('切页保留的草稿')

    // 3. Creating a new note on Workbench when 3 pinned notes exist places the new note in view and focuses it
    fireEvent.click(screen.getByRole('button', { name: '新建便签' }))
    await waitFor(() => {
      expect(mockState.notes).toHaveLength(5)
      const textareas = screen.getAllByLabelText('便签内容') as HTMLTextAreaElement[]
      expect(textareas[0]?.value).toBe('')
      expect(document.activeElement).toBe(textareas[0])
    })
  })

  it('keeps quick todo input disabled while saving across route switch and never lets a late receipt wipe a newer draft', async () => {
    const baseImpl = invokeMock.getMockImplementation()!
    let resolveSave!: (value: unknown) => void
    invokeMock.mockImplementation((cmd, rawArgs) => {
      if (cmd === 'hub_todo_upsert') {
        return new Promise((resolve) => {
          resolveSave = resolve
        })
      }
      return baseImpl(cmd, rawArgs)
    })

    render(<App language="zh" connect={hubHost} />)
    await screen.findByText('进行中项目')

    // Switch to '全部' tab so submitted todo has null dueDate, and preserve tab across route switch
    fireEvent.click(within(screen.getByRole('group', { name: '待办筛选' })).getByRole('button', { name: /^全部/ }))
    const quickInput = screen.getByLabelText('快速添加待办') as HTMLInputElement
    fireEvent.change(quickInput, { target: { value: '待办A' } })
    fireEvent.keyDown(quickInput, { key: 'Enter' })

    // Navigate away and back while save is still in-flight
    fireEvent.click(screen.getByRole('button', { name: /^便签/ }))
    await screen.findByRole('heading', { name: '速记便笺' })
    fireEvent.click(screen.getByRole('button', { name: '工作台' }))

    const restoredInput = (await screen.findByLabelText('快速添加待办')) as HTMLInputElement
    expect(restoredInput.disabled).toBe(true)
    expect(restoredInput.value).toBe('待办A')
    expect(within(screen.getByRole('group', { name: '待办筛选' })).getByRole('button', { name: /^全部/ }).getAttribute('aria-pressed')).toBe('true')

    // Complete save and verify input clears cleanly and re-enables
    mockState.revision += 1
    mockState.todos.push({
      id: 'todo-a', title: '待办A', completed: false, dueDate: null, projectId: null,
      priority: 'medium', tags: [], kind: 'todo', progress: 0, subtasks: [],
      sourceNoteId: null, completedAt: null, createdAt: 1, updatedAt: 1,
    })
    resolveSave(structuredClone(mockState))
    await waitFor(() => {
      expect(restoredInput.disabled).toBe(false)
      expect(restoredInput.value).toBe('')
    })
  })

  it('focuses the newly created note only on clean single-revision creation and skips autofocus on multi-revision concurrent receipt', async () => {
    const baseImpl = invokeMock.getMockImplementation()!
    let mode: 'single' | 'concurrent' = 'single'
    invokeMock.mockImplementation(async (cmd, rawArgs) => {
      if (cmd === 'hub_note_upsert') {
        const now = Math.floor(Date.now() / 1000)
        if (mode === 'single') {
          mockState.notes.unshift({
            id: 'note-local-clean',
            content: '',
            color: 'yellow',
            pinned: false,
            convertedTodoId: null,
            createdAt: now,
            updatedAt: now,
          })
          mockState.revision += 1
        } else {
          // 模拟幂等重试跨多修订返回：本窗新建已被删，外窗新增另一条同色空便笺，绝不能误聚焦外窗便笺
          mockState.notes.unshift({
            id: 'note-external-only',
            content: '',
            color: 'yellow',
            pinned: false,
            convertedTodoId: null,
            createdAt: now,
            updatedAt: now,
          })
          mockState.revision += 2
        }
        return structuredClone(mockState)
      }
      return baseImpl(cmd, rawArgs)
    })

    render(<App language="zh" connect={hubHost} />)
    await screen.findByText('进行中项目')

    const createBtn = screen.getByRole('button', { name: '新建便签' })
    fireEvent.click(createBtn)
    await waitFor(() => {
      const textareas = screen.getAllByLabelText('便签内容') as HTMLTextAreaElement[]
      expect(textareas).toHaveLength(1)
      expect(document.activeElement).toBe(textareas[0])
    })

    mode = 'concurrent'
    createBtn.focus()
    fireEvent.click(createBtn)
    await waitFor(() => {
      expect(screen.getAllByLabelText('便签内容')).toHaveLength(2)
    })
    expect(document.activeElement?.tagName).not.toBe('TEXTAREA')
  })

  it('does not autofocus an ambiguous note when two identical empty yellow notes arrive in the same receipt', async () => {
    const baseImpl = invokeMock.getMockImplementation()!
    invokeMock.mockImplementation(async (cmd, rawArgs) => {
      if (cmd === 'hub_note_upsert') {
        const now = Math.floor(Date.now() / 1000)
        // 模拟幂等重试同时返回本窗与外窗两条完全同色的空便笺，无法唯一归属时绝不误抢焦点
        mockState.notes.unshift({
          id: 'note-local',
          content: '',
          color: 'yellow',
          pinned: false,
          convertedTodoId: null,
          createdAt: now - 1,
          updatedAt: now - 1,
        })
        mockState.notes.unshift({
          id: 'note-other-window',
          content: '',
          color: 'yellow',
          pinned: false,
          convertedTodoId: null,
          createdAt: now,
          updatedAt: now,
        })
        mockState.revision += 1
        return structuredClone(mockState)
      }
      return baseImpl(cmd, rawArgs)
    })

    render(<App language="zh" connect={hubHost} />)
    await screen.findByText('进行中项目')

    const createBtn = screen.getByRole('button', { name: '新建便签' })
    createBtn.focus()
    fireEvent.click(createBtn)
    await waitFor(() => {
      expect(screen.getAllByLabelText('便签内容')).toHaveLength(2)
    })
    expect(document.activeElement?.tagName).not.toBe('TEXTAREA')
  })
})

it('快速开始取消选择留在原工作台，跳过后可从常驻入口再次打开', async () => {
  const original = invokeMock.getMockImplementation()!
  invokeMock.mockImplementation(async (cmd, args) => cmd === 'folder_pick' ? null : original(cmd, args))
  render(<App language="zh" connect={hubHost} />)
  fireEvent.click(await screen.findByRole('button', { name: '打开文件夹' }))
  await waitFor(() => expect(invokeMock).toHaveBeenCalledWith('folder_pick', { session: workspaceFixture.session }))
  fireEvent.click(screen.getByRole('button', { name: '跳过引导' }))
  expect(screen.queryByRole('button', { name: '打开已有项目' })).toBeNull()
  fireEvent.click(screen.getByRole('button', { name: '开始使用' }))
  expect(document.activeElement).toBe(screen.getByRole('button', { name: '打开文件夹' }))
  expect(mockState.projects).toHaveLength(0)
})
