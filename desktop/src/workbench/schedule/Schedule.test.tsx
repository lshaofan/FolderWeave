// @vitest-environment jsdom
import { act, cleanup, fireEvent, screen, waitFor, within } from '@testing-library/react'
import { afterEach, expect, it, vi } from 'vitest'
import type { HubState, HubTodo } from '../../bridge/hub'
import { fixture, send, click, change } from '../canvasFixture'
vi.mock('@tauri-apps/api/core', () => ({ invoke: vi.fn() }))
afterEach(() => {
  cleanup()
  send.mockReset()
  vi.restoreAllMocks()
})
const calls = (command = 'hub_schedule_apply') => send.mock.calls.filter(([op]) => op === command).map(([, a]) => a)
const previews = () => calls('hub_schedule_preview')
async function setup(mode: 'organize' | 'readOnly' = 'organize') {
  const { mount } = fixture()
  const original = send.getMockImplementation()!
  let state = (await original('hub_state_read', {})) as HubState
  const p = state.projects[0]!
  state.projects.push({ ...p, id: 'u', name: '补排项目', folders: [] })
  p.progressMode = 'byWeight'
  p.startDate = '2028-02-28'
  p.dueDate = '2028-02-29'
  state.todos = ['设计', '加工', '验收', '别的项目'].map(
    (title, i) =>
      ({
        title,
        id: 't' + i,
        kind: 'task',
        projectId: i === 3 ? 'u' : 'p',
        startDate: i === 0 ? '2028-02-26' : '2028-02-27',
        dueDate: i === 0 ? '2028-02-29' : '2028-03-03',
        weight: i === 2 ? 0 : 1,
        weightExcluded: i === 2,
        dependencies: [],
        milestone: i === 2,
        subtasks: [],
        completed: false,
        progress: 0,
        priority: 'medium',
        tags: [],
        completedAt: null,
        sourceNoteId: null,
        createdAt: 1,
        updatedAt: 1,
      }) as HubTodo,
  )
  const control = {
    error: '',
    conflicts: [] as object[],
    alter: false,
    hold: undefined as Promise<void> | undefined,
    refresh: () => {
      state = { ...state, revision: state.revision + 1 }
      window.dispatchEvent(new Event('folderweave-hub-inbox-changed'))
    },
  }
  send.mockImplementation(async (cmd, args) => {
    if (cmd === 'hub_schedule_preview') {
      await control.hold
      if (control.error) throw { code: control.error }
      const { query } = args as { query: { changes: object[] } }
      return { previewId: 'proof', changes: control.alter ? [] : query.changes, conflicts: control.conflicts }
    }
    if (cmd === 'hub_schedule_apply') {
      const { input } = args as { input: { changes: { kind: string; id: string }[] } }
      state = structuredClone(state)
      for (const { kind, id, ...patch } of input.changes)
        Object.assign((kind === 'project' ? state.projects : state.todos).find((x) => x.id === id)!, patch)
      state.revision++
      return state
    }
    if (cmd === 'hub_state_read' || cmd === 'hub_project_touch' || cmd === 'hub_todo_upsert') return state
    if (cmd === 'hub_todo_detail') return { spaceId: 's', revision: 1, todoId: 't2', history: [] }
    return original(cmd, args)
  })
  await mount(mode)
  return { control, state }
}
const timeline = () => {
  fireEvent.click(screen.getAllByRole('button', { name: /^项目/ })[0]!)
  click('时间轴')
}
it('跨项目时间条方向键移动跨闰月，取消不写；补排期确认精确使用预览与修订', async () => {
  await setup()
  timeline()
  fireEvent.keyDown(document.querySelector('.hub-timeline-bar')!, { key: 'ArrowRight' })
  click('预览排期')
  await screen.findByText('确认应用')
  expect(previews()[0]).toEqual({
    session: 'session',
    version: 1,
    query: {
      spaceId: 's',
      expectedRevision: 1,
      changes: [{ kind: 'project', id: 'p', startDate: '2028-02-29', dueDate: '2028-03-01' }],
    },
  })
  click('取消')
  expect(calls()).toHaveLength(0)
  click('补排期')
  change('开始日期', '2028-02-29')
  change('截止日期', '2028-03-04')
  click('预览排期')
  fireEvent.click(await screen.findByText('确认应用'))
  await waitFor(() =>
    expect(calls()[0]).toEqual({
      session: 'session',
      version: 1,
      input: {
        previewId: 'proof',
        changes: [{ kind: 'project', id: 'u', startDate: '2028-02-29', dueDate: '2028-03-04' }],
      },
      guard: { spaceId: 's', expectedRevision: 1, operationId: expect.any(String) },
    }),
  )
  expect(calls('hub_project_update')).toHaveLength(0)
  await screen.findByText('2028-02-29 – 2028-03-04')
})
it('任务依赖冲突给出日期和后继调整入口，复核多处修改再确认', async () => {
  const { control } = await setup()
  click('甘特图')
  click('编辑排期 · 加工')
  expect(screen.queryByText('别的项目')).toBeNull()
  change('添加前置任务', 't0')
  change('权重', '0')
  fireEvent.click(screen.getByLabelText('里程碑'))
  control.conflicts = [
    {
      predecessorId: 't0',
      successorId: 't1',
      predecessorDueDate: '2028-02-29',
      successorStartDate: '2028-02-27',
      delayDays: 2,
    },
  ]
  click('预览排期')
  await screen.findByText('调整后继')
  expect(screen.getByRole('alert').textContent).toMatch(/设计.*2028-02-29.*加工.*2028-02-27.*2 天/)
  expect((screen.getByText('确认应用') as HTMLButtonElement).disabled).toBe(true)
  expect(calls()).toHaveLength(0)
  click('调整后继')
  change('开始日期', '2028-02-29')
  click('编辑排期 · 设计')
  change('权重', '3')
  control.conflicts = []
  click('预览排期')
  fireEvent.click(await screen.findByText('确认应用'))
  await waitFor(() =>
    expect(calls()[0]).toMatchObject({
      input: {
        changes: expect.arrayContaining([
          { kind: 'todo', id: 't0', weight: 3 },
          { kind: 'todo', id: 't1', dependencies: ['t0'], weight: 0, milestone: true, startDate: '2028-02-29' },
        ]),
      },
    }),
  )
  expect(calls('hub_todo_upsert')).toHaveLength(0)
})
it('循环和错配预览不能确认，保留用户选择', async () => {
  const { control } = await setup()
  click('甘特图')
  click('编辑排期 · 设计')
  change('添加前置任务', 't2')
  control.error = 'PROJECT_CYCLE'
  click('预览排期')
  await screen.findByText(/不能形成循环/)
  expect(screen.getByRole('button', { name: '移除前置 · 验收' })).toBeTruthy()
  control.error = ''
  control.alter = true
  click('预览排期')
  await screen.findByText(/预览.*不一致/)
  expect(calls()).toHaveLength(0)
})
it('只读项目可以核对甘特图，不能调期、连线或提交', async () => {
  await setup('readOnly')
  click('甘特图')
  expect(screen.getByRole('button', { name: '编辑排期 · 加工' })).toBeTruthy()
  expect((screen.getByLabelText('权重') as HTMLInputElement).matches(':disabled')).toBe(true)
  expect(screen.queryByText('预览排期')).toBeNull()
  expect(screen.queryByLabelText('拉出依赖 · 加工')).toBeNull()
})
it('已有零权重任务仍可在详情改名，普通保存不回写权重', async () => {
  await setup()
  fireEvent.click(screen.getAllByRole('button', { name: /^待办/ })[0]!)
  const row = document.querySelector('[data-todo-row="t2"]')!
  fireEvent.keyDown(row, { key: ' ' })
  await screen.findByText('任务详情')
  change('标题', '最终验收')
  click('保存更改')
  await waitFor(() => expect(calls('hub_todo_upsert')[0]).toMatchObject({ input: { id: 't2', title: '最终验收' } }))
  expect((calls('hub_todo_upsert')[0] as { input: object }).input).not.toHaveProperty('weight')
})
it('拖柄只为同项目后继添加依赖，预演包含零总权重，取消清除整个草稿', async () => {
  await setup()
  click('甘特图')
  const row = document.querySelector('[data-schedule-key="todo:t1"]')!
  const drag = { dataTransfer: { setData: vi.fn(), effectAllowed: 'all', dropEffect: 'none' } }
  fireEvent.drop(row, drag)
  expect((screen.getByText('预览排期') as HTMLButtonElement).disabled).toBe(true)
  fireEvent.dragStart(screen.getByLabelText('拉出依赖 · 设计'), drag)
  fireEvent.dragOver(row, drag)
  fireEvent.drop(row, drag)
  expect(screen.getByLabelText('移除前置 · 设计')).toBeTruthy()
  change('权重', '0')
  click('编辑排期 · 设计')
  change('权重', '0')
  click('预览排期')
  await screen.findByText('确认应用')
  expect(screen.getByText(/总权重为 0.*0%/)).toBeTruthy()
  expect(previews()[0]).toMatchObject({
    query: {
      changes: [
        { kind: 'todo', id: 't0', weight: 0 },
        { kind: 'todo', id: 't1', weight: 0, dependencies: ['t0'] },
      ],
    },
  })
  click('取消')
  click('编辑排期 · 加工')
  expect(screen.queryByLabelText('移除前置 · 设计')).toBeNull()
  expect(calls()).toHaveLength(0)
})
it('预演期间工作台变更时忽略迟到的确认，取消后使用当前修订重新预演', async () => {
  const { control } = await setup()
  click('甘特图')
  let release!: () => void
  control.hold = new Promise<void>((resolve) => {
    release = resolve
  })
  change('权重', '2')
  click('预览排期')
  await act(async () => {
    control.refresh()
  })
  await act(async () => {
    release()
  })
  expect(screen.queryByText('确认应用')).toBeNull()
  expect(screen.queryByText('正在预览…')).toBeNull()
  expect(screen.getByRole('alert').textContent).toMatch(/工作台已变化/)
  expect(calls()).toHaveLength(0)
  click('取消')
  change('权重', '3')
  click('预览排期')
  await screen.findByText('确认应用')
  expect(previews()[1]).toMatchObject({
    query: { expectedRevision: 2, changes: [{ kind: 'todo', id: 't0', weight: 3 }] },
  })
})
it('甘特确认后日历显示同一任务开始和里程碑，打开详情核对两端日期', async () => {
  await setup()
  click('甘特图')
  const now = new Date()
  const fmt = (d: Date) =>
    [d.getFullYear(), String(d.getMonth() + 1).padStart(2, '0'), String(d.getDate()).padStart(2, '0')].join('-')
  const monday = new Date(now.getFullYear(), now.getMonth(), now.getDate() - ((now.getDay() + 6) % 7))
  const start = fmt(monday)
  monday.setDate(monday.getDate() + 2)
  const due = fmt(monday)
  change('开始日期', start)
  change('截止日期', due)
  fireEvent.click(screen.getByLabelText('里程碑'))
  click('预览排期')
  fireEvent.click(await screen.findByText('确认应用'))
  await screen.findByText('已应用排期')
  fireEvent.click(screen.getAllByRole('button', { name: /^待办/ })[0]!)
  fireEvent.click(screen.getByText('日历'))
  expect(screen.getByTitle('开始 · 设计').getAttribute('data-todo-open')).toBe('t0')
  fireEvent.click(screen.getByTitle('里程碑 · 设计'))
  await screen.findByText('任务详情')
  expect((screen.getByLabelText('开始日期') as HTMLInputElement).value).toBe(start)
  expect((screen.getByLabelText('截止日期') as HTMLInputElement).value).toBe(due)
})
it('移除期独立任务改期与里程碑冲突，按原 ID 打开编辑，两处修正后才按新修订恢复', async () => {
  const { state, control } = await setup()
  const removed = {
    id: 'old',
    name: '旧项目',
    removedAt: 1,
    scheduleConflicts: [
      {
        predecessorId: 't0',
        successorId: 't1',
        predecessorDueDate: '2028-02-29',
        successorStartDate: '2028-02-27',
        delayDays: 2,
      },
    ],
    missingMilestoneTodoIds: ['t2'],
  }
  state.removedProjects = [removed]
  for (const t of state.todos.slice(0, 3)) t.projectId = null
  state.todos[2]!.dueDate = null
  state.todos[2]!.milestone = false
  await act(async () => {
    control.refresh()
  })
  const original = send.getMockImplementation()!
  const current = structuredClone(state)
  current.revision = 2
  send.mockImplementation(async (cmd, args) => {
    if (cmd === 'hub_todo_upsert') {
      const { input } = args as { input: { id: string } }
      Object.assign(current.todos.find((t) => t.id === input.id)!, input)
      if (input.id === 't1') removed.scheduleConflicts = []
      if (input.id === 't2') removed.missingMilestoneTodoIds = []
      current.removedProjects = [removed]
      current.revision++
      return structuredClone(current)
    }
    if (cmd === 'hub_project_restore') return { ...current, removedProjects: [], revision: 5 }
    return original(cmd, args)
  })
  timeline()
  click('已移除')
  expect((screen.getByText('恢复项目') as HTMLButtonElement).disabled).toBe(true)
  expect(screen.getByText(/设计.*2028-02-29.*加工.*2028-02-27/)).toBeTruthy()
  click('调整后继 · 加工')
  change('开始日期', '2028-02-29')
  click('保存更改')
  await screen.findByText('已保存')
  fireEvent.keyDown(window, { key: 'Escape' })
  expect((screen.getByText('恢复项目') as HTMLButtonElement).disabled).toBe(true)
  click('补截止日期 · 验收')
  change('截止日期', '2028-03-04')
  click('保存更改')
  await screen.findByText('已保存')
  fireEvent.keyDown(window, { key: 'Escape' })
  expect(calls('hub_todo_upsert')).toMatchObject([
    { input: { id: 't1', startDate: '2028-02-29' } },
    { input: { id: 't2', dueDate: '2028-03-04' } },
  ])
  click('恢复项目')
  await waitFor(() =>
    expect(calls('hub_project_restore')).toMatchObject([{ projectId: 'old', guard: { expectedRevision: 4 } }]),
  )
})
it('甘特展示本项目遗留的后继截止日冲突，按任务选中且不阻止独立项目改期', async () => {
  const { state, control } = await setup()
  Object.assign(state.todos[1]!, { dependencies: ['t0'], startDate: null, dueDate: '2028-02-27' })
  const conflict = {
    predecessorId: 't0',
    successorId: 't1',
    predecessorDueDate: '2028-02-29',
    successorStartDate: '2028-02-27',
    delayDays: 2,
  }
  Object.assign(state, {
    scheduleConflicts: [conflict, { ...conflict, predecessorId: 'not-here', successorId: 't3' }],
  })
  await act(async () => {
    control.refresh()
  })
  click('甘特图')
  expect(screen.getByRole('alert').textContent).toMatch(/设计.*2028-02-29.*加工.*2028-02-27/)
  expect(screen.queryByText(/别的项目/)).toBeNull()
  click('调整后继')
  expect((screen.getByLabelText('截止日期') as HTMLInputElement).value).toBe('2028-02-27')
  change('截止日期', '2028-02-29')
  click('预览排期')
  await screen.findByText('确认应用')
  expect(previews()[0]).toMatchObject({ query: { changes: [{ kind: 'todo', id: 't1', dueDate: '2028-02-29' }] } })
  click('取消')
  click('返回')
  timeline()
  click('补排期')
  change('开始日期', '2028-03-01')
  click('预览排期')
  expect(((await screen.findByText('确认应用')) as HTMLButtonElement).disabled).toBe(false)
})

const todosPage = () => fireEvent.click(screen.getAllByRole('button', { name: /^待办/ })[0]!)
async function openDetail(id: string) {
  todosPage()
  fireEvent.keyDown(document.querySelector('[data-todo-row="' + id + '"]')!, { key: ' ' })
  await screen.findByText('任务详情')
}
it('日历当日事项和两周清单共同应用项目、优先级、标签和状态，按筛选后的原 ID 勾选', async () => {
  const { state, control } = await setup()
  const today = new Date()
  const date = [
    today.getFullYear(),
    String(today.getMonth() + 1).padStart(2, '0'),
    String(today.getDate()).padStart(2, '0'),
  ].join('-')
  state.todos = Array.from({ length: 5 }, (_, i) => ({
    ...state.todos[0]!,
    id: 'same' + i,
    title: '同名',
    dueDate: date,
    startDate: date,
    priority: i === 1 ? 'high' : 'medium',
    projectId: i === 0 ? 'u' : 'p',
    tags: i === 2 ? [] : ['目标'],
    completed: i === 3,
  }))
  await act(async () => {
    control.refresh()
  })
  todosPage()
  fireEvent.click(screen.getByText('日历'))
  const rows = () =>
    Array.from(document.querySelectorAll<HTMLElement>('aside [data-todo-row]')).map((el) => el.dataset.todoRow)
  change('按项目筛选', 'p')
  expect(rows()).not.toContain('same0')
  change('按优先级筛选', 'medium')
  expect(rows()).not.toContain('same1')
  change('按标签筛选', '目标')
  expect(rows()).not.toContain('same2')
  change('按状态筛选', 'open')
  expect(rows()).toEqual(['same4', 'same4'])
  change('按状态筛选', 'completed')
  expect(rows()).toEqual(['same3'])
  fireEvent.click(document.querySelector('aside [data-todo-row] input[type=checkbox]')!)
  await waitFor(() =>
    expect(calls('hub_todo_upsert')[0]).toMatchObject({ input: { id: 'same3', completed: false } }),
  )
})
it('甘特重名分配不抢已有后缀，选中、预览与任务详情前置显示同一标签', async () => {
  const { state, control } = await setup()
  state.todos.forEach((t, i) => Object.assign(t, { projectId: 'p', title: ['设计', '设计', '设计 #2', '交付'][i] }))
  state.todos[3]!.dependencies = ['t0', 't1', 't2']
  await act(async () => {
    control.refresh()
  })
  click('甘特图')
  const labels = Array.from(document.querySelectorAll('.gantt-choose strong'))
    .slice(1)
    .map((el) => el.textContent!)
  expect(new Set(labels).size).toBe(4)
  expect(labels[2]).toBe('设计 #2')
  click('编辑排期 · 交付')
  click('移除前置 · ' + labels[0])
  click('预览排期')
  await screen.findByText('确认应用')
  expect(screen.getByText(/前置任务 ·/).textContent).toContain(labels.slice(0, 3).join('、'))
  click('取消')
  click('返回')
  await openDetail('t3')
  for (const label of labels.slice(0, 3)) expect(screen.getByText('前置任务 · ' + label)).toBeTruthy()
})
const taskConflict = {
  predecessorId: 't0',
  successorId: 't1',
  predecessorDueDate: '2028-03-02',
  successorStartDate: '2028-02-27',
  delayDays: 4,
}
it('前置任务详情改期冲突先核实日期和对象，不写入，调整后方可保存', async () => {
  const { state, control } = await setup()
  state.todos[1]!.dependencies = ['t0']
  await act(async () => {
    control.refresh()
  })
  await openDetail('t0')
  control.conflicts = [taskConflict]
  const date = within(document.querySelector<HTMLElement>('.hub-todo-detail')!).getByLabelText('截止日期')
  fireEvent.change(date, { target: { value: '2028-03-02' } })
  click('保存更改')
  await screen.findByText(/设计.*2028-03-02.*加工.*2028-02-27.*4 天/)
  expect(previews()[0]).toMatchObject({
    query: { expectedRevision: 2, changes: [{ kind: 'todo', id: 't0', dueDate: '2028-03-02' }] },
  })
  expect(calls('hub_todo_upsert')).toHaveLength(0)
  control.conflicts = []
  fireEvent.change(date, { target: { value: '2028-02-27' } })
  click('保存更改')
  await waitFor(() =>
    expect(calls('hub_todo_upsert')[0]).toMatchObject({
      input: { id: 't0', dueDate: '2028-02-27' },
      guard: { expectedRevision: 2 },
    }),
  )
  expect(calls()).toHaveLength(0)
})
it('后继任务详情改期后继续编辑，迟到的预演不能提交旧日期或提示旧冲突', async () => {
  const { state, control } = await setup()
  state.todos[1]!.dependencies = ['t0']
  await act(async () => {
    control.refresh()
  })
  await openDetail('t1')
  let finish!: () => void
  control.hold = new Promise((resolve) => {
    finish = resolve
  })
  change('开始日期', '2028-02-29')
  click('保存更改')
  expect(previews()).toHaveLength(1)
  change('开始日期', '2028-03-01')
  await act(async () => {
    finish()
  })
  expect(calls('hub_todo_upsert')).toHaveLength(0)
  expect((screen.getByLabelText('开始日期') as HTMLInputElement).value).toBe('2028-03-01')
  click('保存更改')
  await waitFor(() =>
    expect(calls('hub_todo_upsert')[0]).toMatchObject({ input: { id: 't1', startDate: '2028-03-01' } }),
  )
})
it('权重调整逐级汇总，父级取直属子项目等权平均，止于手动进度', async () => {
  const { state, control } = await setup()
  const [child, parent] = state.projects
  const root = { ...child!, id: 'm', name: '手动最上级', progressMode: 'manual' as const }
  Object.assign(child!, { progress: 50, parentId: 'u' })
  Object.assign(parent!, { name: '父级项目', progress: 50, parentId: 'g', progressMode: 'bySubprojects' })
  state.projects.push(
    { ...parent!, id: 'g', name: '祖级项目', parentId: 'm', progress: 51 },
    { ...child!, id: 'sibling', name: '另一个', parentId: 'g', progress: 51 },
    root,
  )
  state.todos[0]!.completed = true
  await act(async () => {
    control.refresh()
  })
  click('甘特图')
  change('权重', '0')
  click('预览排期')
  await screen.findByText('确认应用')
  expect(screen.getByText(/档案项目.*50% → 0%/)).toBeTruthy()
  expect(screen.getByText(/父级项目.*50% → 0%/)).toBeTruthy()
  expect(screen.getByText(/祖级项目.*51% → 26%/)).toBeTruthy()
  expect(document.querySelector('.schedule-review')!.textContent).not.toContain('手动最上级')
  expect(calls()).toHaveLength(0)
})
it('预演未完成就更换修订，不根据旧回执保存详情或显示旧任务冲突', async () => {
  const { state, control } = await setup()
  state.todos[1]!.dependencies = ['t0']
  await act(async () => {
    control.refresh()
  })
  await openDetail('t1')
  let finish!: () => void
  control.hold = new Promise((resolve) => {
    finish = resolve
  })
  control.conflicts = [taskConflict]
  change('开始日期', '2028-02-28')
  click('保存更改')
  expect(previews()).toHaveLength(1)
  await act(async () => {
    control.refresh()
  })
  await act(async () => {
    finish()
  })
  expect(screen.getByText(/工作台已变化，请保留输入/)).toBeTruthy()
  expect(screen.queryByText(/后继需顺延/)).toBeNull()
  expect(calls('hub_todo_upsert')).toHaveLength(0)
})
it('恢复冲突中的重名任务和原名后缀分别指向对应独立任务', async () => {
  const { state, control } = await setup()
  state.todos.forEach((t, i) =>
    Object.assign(t, { projectId: null, title: ['设计', '设计', '设计 #2', '交付'][i] }),
  )
  state.removedProjects = [
    { id: 'removed', name: '原项目', removedAt: 1, missingMilestoneTodoIds: ['t0', 't1', 't2'] },
  ]
  await act(async () => {
    control.refresh()
  })
  timeline()
  click('已移除')
  const labels = screen.getAllByRole('button', { name: /补截止日期 ·/ }).map((el) => el.getAttribute('aria-label'))
  expect(new Set(labels).size).toBe(3)
  expect(screen.getByLabelText('补截止日期 · 设计 #2').getAttribute('data-todo-row')).toBe('t2')
})
