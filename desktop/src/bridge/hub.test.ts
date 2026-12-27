import { beforeEach, describe, expect, it, vi } from 'vitest'

vi.mock('@tauri-apps/api/core', () => ({
  invoke: vi.fn(),
}))

import { invoke } from '@tauri-apps/api/core'
import {
  computeWorkbenchMetrics,
  createDefaultHubState,
  hubBackupCreate,
  hubCanvasImageRead,
  hubCanvasTargets,
  hubBackupRestore,
  hubExportCsv,
  hubImportLegacyProject,
  hubKnowledgeDelete,
  hubKnowledgeRestoreVersion,
  hubKnowledgeTrash,
  hubKnowledgeUpsert,
  hubLibraryAttachFile,
  hubLibraryItemDelete,
  hubLibraryItemUpsert,
  hubLibraryTypeUpsert,
  hubNoteDelete,
  hubNoteToTodo,
  hubNoteUpsert,
  hubPackageExport,
  hubPackageImport,
  hubPickParentFolder,
  hubPrefsSave,
  hubProjectCanvasMetaSave,
  hubProjectCreate,
  hubProjectCreateFolder,
  hubProjectDelete,
  hubProjectRestore,
  hubProjectLinkFolder,
  hubProjectOpenFolder,
  hubProjectTouch,
  hubProjectUnlinkFolder,
  hubProjectUpdate,
  hubSeedSamples,
  hubStateRead,
  hubTargetResolve,
  hubTodoDelete,
  hubTodoTargets,
  hubTodoUpsert,
  isProjectDone,
  isProjectNeedsAttention,
  serializeCompletedTodosCsv,
  serializeProjectsCsv,
  withUtf8Bom,
  type HubProject,
  type HubStage,
  type HubTodo,
} from './hub'

const invokeMock = vi.mocked(invoke)

function makeProject(overrides: Partial<HubProject> = {}): HubProject {
  return {
    id: 'p1',
    name: '示范项目',
    notes: '',
    department: '工程部',
    code: 'PRJ-001',
    projectType: '日常工作',
    stageId: 'stage-progress',
    progress: 50,
    manualProgress: false,
    startDate: null,
    dueDate: null,
    members: [],
    folders: [],
    inboxItems: [],
    pinned: false,
    lastOpenedAt: 1_766_300_000_000,
    updatedAt: 1_766_300_000_000,
    createdAt: 1_766_200_000_000,
    ...overrides,
  }
}

function makeTodo(overrides: Partial<HubTodo> = {}): HubTodo {
  return {
    id: 't1',
    title: '跟进评审意见',
    completed: false,
    dueDate: null,
    projectId: null,
    priority: 'medium',
    tags: [],
    kind: 'todo',
    progress: 0,
    subtasks: [],
    sourceNoteId: null,
    completedAt: null,
    createdAt: 1_766_200_000_000,
    updatedAt: 1_766_300_000_000,
    ...overrides,
  }
}

describe('hub defaults and pure domain helpers', () => {
  it('creates clean default hub state aligned with Rust workbench_hub and autoBackupEnabled off', () => {
    const state = createDefaultHubState('space-alpha')
    expect(state.version).toBe(1)
    expect(state.spaceId).toBe('space-alpha')
    expect(state.prefs.autoBackupEnabled).toBe(false)
    expect(state.prefs.stages.map(s => s.id)).toEqual([
      'stage-plan',
      'stage-progress',
      'stage-summary',
      'stage-done',
    ])
    expect(state.prefs.stages[3]?.isDone).toBe(true)
    expect(state.libraryTypes).toHaveLength(6)
    expect(state.prefs.folderTemplates).toHaveLength(1)
    expect(state.prefs.folderTemplates[0]).toMatchObject({
      id: 'tpl-default',
      name: '项目总目录',
      folders: ['01 计划', '02 过程材料', '03 汇报', '04 总结'],
    })
  })

  it('determines project done status from progress, isDone flag, or last stage', () => {
    const customStages: HubStage[] = [
      { id: 's1', name: '启动', color: '#111', defaultProgress: 10 },
      { id: 's2', name: '执行', color: '#222', defaultProgress: 50 },
      { id: 's3', name: '收尾', color: '#333', defaultProgress: 90 },
    ]
    expect(isProjectDone(makeProject({ stageId: 's2', progress: 50 }), customStages)).toBe(false)
    expect(isProjectDone(makeProject({ stageId: 's2', progress: 100 }), customStages)).toBe(true)
    expect(isProjectDone(makeProject({ stageId: 's3', progress: 80 }), customStages)).toBe(true)

    const withExplicitDone: HubStage[] = [
      { id: 's1', name: '启动', color: '#111', defaultProgress: 10 },
      { id: 's2', name: '已归档', color: '#222', defaultProgress: 100, isDone: true },
      { id: 's3', name: '挂起', color: '#333', defaultProgress: 0 },
    ]
    expect(isProjectDone(makeProject({ stageId: 's2', progress: 40 }), withExplicitDone)).toBe(true)
  })

  it('已指明状态时，进行中项目和截止提醒分别按状态统计，不看进度或末阶段', () => {
    const state = createDefaultHubState()
    const stageId = state.prefs.stages.at(-1)!.id
    state.projects = (['inProgress', 'paused', 'completed', 'notStarted', 'cancelled', 'archived'] as const)
      .map((lifecycleStatus,i) => makeProject({id: 'p'+i, stageId, lifecycleStatus, progress:100, dueDate:'2028-02-29'}))
    const metrics = computeWorkbenchMetrics(state, '2028-02-28')
    expect(metrics.activeProjectsCount).toBe(1)
    expect(metrics.dueWithin14DaysCount).toBe(3)
  })

  it('applies the T02 3-in-1 attention formula plus offline linked folder check', () => {
    const stages = createDefaultHubState().prefs.stages
    const today = '2026-12-21'

    // 1) Overdue & not done -> needs attention
    expect(
      isProjectNeedsAttention(makeProject({ dueDate: '2026-12-20' }), [], stages, today),
    ).toBe(true)
    // Overdue & already done -> does not trigger due-date branch
    expect(
      isProjectNeedsAttention(
        makeProject({ stageId: 'stage-done', progress: 100, dueDate: '2026-12-20' }),
        [],
        stages,
        today,
      ),
    ).toBe(false)

    // 2) Due within 14 days & not done -> needs attention; day 15 -> false
    expect(
      isProjectNeedsAttention(makeProject({ dueDate: '2027-01-04' }), [], stages, today),
    ).toBe(true)
    expect(
      isProjectNeedsAttention(makeProject({ dueDate: '2027-01-05' }), [], stages, today),
    ).toBe(false)

    // 3) Overdue incomplete linked todo -> needs attention; completed overdue todo -> false
    const overdueTodo = makeTodo({ id: 't-over', projectId: 'p1', dueDate: '2026-12-19', completed: false })
    const doneOverdueTodo = makeTodo({ id: 't-done', projectId: 'p1', dueDate: '2026-12-19', completed: true })
    expect(isProjectNeedsAttention(makeProject({ id: 'p1' }), [overdueTodo], stages, today)).toBe(true)
    expect(isProjectNeedsAttention(makeProject({ id: 'p1' }), [doneOverdueTodo], stages, today)).toBe(false)

    // 4) Any offline linked folder -> needs attention
    const withOfflineFolder = makeProject({
      folders: [
        {
          id: 'f1',
          name: '外置盘资料',
          displayPath: '/Volumes/Archive/P1',
          kind: 'linked',
          status: 'offline',
          linkedAt: 1_766_000_000_000,
        },
      ],
    })
    expect(isProjectNeedsAttention(withOfflineFolder, [], stages, today)).toBe(true)
  })

  it('computes workbench metrics accurately for projects, todos, weekly review, and 30-day events', () => {
    const state = createDefaultHubState()
    const todayIso = '2026-12-21' // Monday

    const pActiveNear = makeProject({
      id: 'p-near',
      name: '滨江规划方案',
      stageId: 'stage-progress',
      progress: 50,
      startDate: '2026-12-22',
      dueDate: '2026-12-25',
    })
    const pOverdue = makeProject({
      id: 'p-over',
      name: '旧城改造复核',
      stageId: 'stage-summary',
      progress: 75,
      dueDate: '2026-12-18',
    })
    const pHealthy = makeProject({
      id: 'p-far',
      name: '年度研发计划',
      stageId: 'stage-plan',
      progress: 25,
      dueDate: '2027-02-15',
    })
    const pDone = makeProject({
      id: 'p-done',
      name: '历史结项档案',
      stageId: 'stage-done',
      progress: 100,
      dueDate: '2026-12-23',
    })
    state.projects = [pActiveNear, pOverdue, pHealthy, pDone]

    const monNoonSec = Math.floor(new Date(2026, 11, 21, 12, 0, 0).getTime() / 1000)
    const sunNoonMs = new Date(2026, 11, 20, 12, 0, 0).getTime()

    state.todos = [
      makeTodo({ id: 't-today', title: '提交日报', dueDate: '2026-12-21', projectId: 'p-near' }),
      makeTodo({ id: 't-week', title: '周五联审', dueDate: '2026-12-25', projectId: 'p-near' }),
      makeTodo({ id: 't-over', title: '补齐图纸签章', dueDate: '2026-12-19', projectId: 'p-far' }),
      makeTodo({
        id: 't-done-mon',
        title: '完成结构校核',
        completed: true,
        completedAt: monNoonSec,
      }),
      makeTodo({
        id: 't-done-sun',
        title: '整理会议纪要',
        completed: true,
        completedAt: sunNoonMs,
      }),
    ]

    const metrics = computeWorkbenchMetrics(state, todayIso)

    expect(metrics.activeProjectsCount).toBe(3)
    expect(metrics.attentionProjectsCount).toBe(3)
    expect(metrics.dueWithin14DaysCount).toBe(1)

    expect(metrics.stageDistribution).toEqual([
      { stageId: 'stage-plan', name: '计划', color: '#6366f1', count: 1 },
      { stageId: 'stage-progress', name: '推进', color: '#3b82f6', count: 1 },
      { stageId: 'stage-summary', name: '总结', color: '#f59e0b', count: 1 },
      { stageId: 'stage-done', name: '已完成', color: '#10b981', count: 1 },
    ])

    expect(metrics.fourteenDayDots).toHaveLength(14)
    expect(metrics.fourteenDayDots[0]?.date).toBe('2026-12-21')
    expect(metrics.fourteenDayDots[13]?.date).toBe('2027-01-03')
    expect(metrics.fourteenDayDots.find(d => d.date === '2026-12-25')).toEqual({
      date: '2026-12-25',
      hasDue: true,
      count: 1,
    })
    expect(metrics.fourteenDayDots.find(d => d.date === '2026-12-23')?.hasDue).toBe(false)

    expect(metrics.openTodosCount).toBe(3)
    expect(metrics.todayTodosCount).toBe(1)
    expect(metrics.overdueTodosCount).toBe(1)
    expect(metrics.weekRangeLabel).toBe('12/21 – 12/27')
    expect(metrics.weekCompleted).toBe(1)
    expect(metrics.weekCompletedCount).toBe(1)
    expect(metrics.weekPending).toBe(2)
    expect(metrics.weekOverdue).toBe(1)
    expect(metrics.weekCompletionRate).toBe(25)

    expect(metrics.sevenDayDots).toHaveLength(7)
    expect(metrics.sevenDayDots[0]?.date).toBe('2026-12-15')
    expect(metrics.sevenDayDots[5]).toEqual({ date: '2026-12-20', completedCount: 1 })
    expect(metrics.sevenDayDots[6]).toEqual({ date: '2026-12-21', completedCount: 1 })

    expect(metrics.upcomingEvents).toEqual([
      { id: 'todo:t-today', date: '2026-12-21', title: '提交日报', kind: 'todo', projectId: 'p-near' },
      { id: 'project-start:p-near', date: '2026-12-22', title: '滨江规划方案', kind: 'start', projectId: 'p-near' },
      { id: 'project-due:p-near', date: '2026-12-25', title: '滨江规划方案', kind: 'due', projectId: 'p-near' },
      { id: 'todo:t-week', date: '2026-12-25', title: '周五联审', kind: 'todo', projectId: 'p-near' },
    ])

    const emptyMetrics = computeWorkbenchMetrics(createDefaultHubState(), todayIso)
    expect(emptyMetrics.weekCompletionRate).toBeNull()
  })

  it('项目台账仅缺省负责人时回退旧角色，清空或失联不按姓名猜测', () => {
    const old = makeProject({members:[{id:'m',name:'旧负责人',role:'owner',note:''}]})
    const csv = serializeProjectsCsv([old, {...old,ownerContactId:null}, {...old,ownerContactId:'c'}, {...old,ownerContactId:'missing'}],
      [], [{id:'c',name:'已指定',tags:[]}])
    const rows = csv.split('\r\n')
    expect(rows[1]).toContain('旧负责人')
    expect(rows[2]).not.toContain('旧负责人')
    expect(rows[3]).toContain('已指定')
    expect(rows[3]).not.toContain('旧负责人')
    expect(rows[4]).not.toContain('旧负责人')
  })

  it('serializes RFC-4180 CSV without BOM and supports UTF-8 BOM helper', () => {
    const stages = createDefaultHubState().prefs.stages
    const projects: HubProject[] = [
      makeProject({
        id: 'p1',
        name: 'A区, "综合"楼',
        code: 'A-01',
        department: '设计院',
        projectType: '日常工作',
        stageId: 'stage-progress',
        progress: 60,
        startDate: '2026-12-01',
        dueDate: '2026-12-31',
        members: [{ id: 'm1', name: '张工', role: 'owner', note: '' }],
        notes: '第一行\n第二行',
      }),
    ]

    const csv = serializeProjectsCsv(projects, stages)
    expect(csv.startsWith('\uFEFF')).toBe(false)
    expect(csv).toContain('"A区, ""综合""楼"')
    expect(csv).toContain('"第一行\n第二行"')
    expect(csv).toContain('推进')
    expect(csv).toContain('张工')

    const withBom = withUtf8Bom(csv)
    expect(withBom.startsWith('\uFEFF')).toBe(true)
    expect(withUtf8Bom(withBom)).toBe(withBom)

    const doneMs = new Date(2026, 11, 21, 9, 30, 0).getTime()
    const todos: HubTodo[] = [
      makeTodo({
        id: 't-done',
        title: '输出"终稿", 归档',
        completed: true,
        projectId: 'p1',
        priority: 'high',
        dueDate: '2026-12-21',
        completedAt: doneMs,
        tags: ['交付', '评审'],
        kind: 'task',
        progress: 100,
      }),
      makeTodo({ id: 't-open', title: '未完成项', completed: false }),
    ]
    const todoCsv = serializeCompletedTodosCsv(todos, projects)
    expect(todoCsv.startsWith('\uFEFF')).toBe(false)
    expect(todoCsv).toContain('"输出""终稿"", 归档"')
    expect(todoCsv).toContain('2026-12-21')
    expect(todoCsv).not.toContain('未完成项')
  })
})

describe('hub 31 IPC command wrappers', () => {
  const session = 'sess-123'
  const mockState = createDefaultHubState()

  beforeEach(() => {
    invokeMock.mockReset()
  })

  it('按目录条目和稳定 ID 查询同一目标，拒绝空间、修订和对象错配的回执', async () => {
    const base = { spaceId: 'A', projectId: 'p', folderId: 'f', kind: 'file' as const }
    const target = { ...base, revision: 3, catalogRevision: '8', stableId: 'obj', relPath: ['合同.pdf'] }
    const entry = { ...base, expectedRevision: 3, selector: { by: 'entry' as const, relPath: ['合同.pdf'] } }
    invokeMock.mockResolvedValueOnce(target)
    await expect(hubTargetResolve(session, entry)).resolves.toEqual(target)
    expect(invokeMock).toHaveBeenCalledWith('hub_target_resolve', { version: 1, session, query: entry })
    const record = { ...base, expectedRevision: 3, selector: { by: 'record' as const, stableId: 'obj' } }
    invokeMock.mockResolvedValueOnce({ ...target, relPath: ['归档', '合同.pdf'] })
    expect((await hubTargetResolve(session, record)).relPath).toEqual(['归档', '合同.pdf'])
    expect(invokeMock).toHaveBeenLastCalledWith('hub_target_resolve', { version: 1, session, query: record })
    for (const [patch, code] of [
      [{ spaceId: 'B' }, 'STALE_SESSION'], [{ revision: 4 }, 'STALE_REVISION'],
      [{ stableId: 'other' }, 'IDENTITY_CHANGED'], [{ folderId: 'other' }, 'IDENTITY_CHANGED'],
      [{ kind: 'folder' }, 'IDENTITY_CHANGED'],
    ] as const) {
      invokeMock.mockResolvedValueOnce({ ...target, ...patch })
      await expect(hubTargetResolve(session, record)).rejects.toEqual({ code })
    }
  })

  it('关系按根读稳定端点，附件只接受宿主的本地图片', async () => {
    const query = { spaceId: 'A', projectId: 'p1', folderId: 'f1', expectedRevision: 2 }
    const reply = { spaceId: 'A', projectId: 'p1', folderId: 'f1', revision: 2, catalogRevision: 'c1',
      entries: [{ stableId: 'one', kind: 'file', relPath: ['合同.pdf'] }],
      unresolved: [{ stableId: 'two', kind: 'folder', code: 'NOT_FOUND' }] }
    invokeMock.mockResolvedValueOnce(reply)
    expect(await hubCanvasTargets(session, query)).toEqual(reply)
    expect(invokeMock).toHaveBeenCalledWith('hub_canvas_targets', { session, query, version: 1 })
    invokeMock.mockResolvedValueOnce({ ...reply, folderId: 'f2' })
    await expect(hubCanvasTargets(session, query)).rejects.toEqual({ code: 'IDENTITY_CHANGED' })
    invokeMock.mockResolvedValueOnce('data:image/png;base64,AAAA')
    expect(await hubCanvasImageRead(session, 'p1', 'card1', 'image1')).toEqual('data:image/png;base64,AAAA')
    expect(invokeMock).toHaveBeenLastCalledWith('hub_canvas_image_read', {
      session, version: 1, projectId: 'p1', cardId: 'card1', attachmentId: 'image1',
    })
    for (const bad of ['https://offline.invalid/secret.jpg', 'data:image/svg+xml;base64,AAAA']) {
      invokeMock.mockResolvedValueOnce(bad)
      await expect(hubCanvasImageRead(session, 'p1', 'card1', 'image1')).rejects.toEqual({ code: 'UNSUPPORTED_VERSION' })
    }
  })

  it('按根批读待办，拒绝错空间、错目录、旧修订与错位置', async () => {
    const query = { spaceId: 'A', projectId: 'p', folderId: 'f0', expectedRevision: 2 }
    const reply = { spaceId: 'A', projectId: 'p', folderId: 'f0', revision: 2, catalogRevision: 'c',
      entries: [{ stableId: 'stable', kind: 'file', todoIds: ['todo'], openCount: 1, relPath: ['合同.txt'] }], unresolved: [] }
    invokeMock.mockResolvedValueOnce(reply)
    expect(await hubTodoTargets(session, query)).toEqual(reply)
    expect(invokeMock).toHaveBeenCalledWith('hub_todo_targets', { version: 1, session, query })
    for (const [patch, code] of [
      [{ spaceId: 'B' }, 'STALE_SESSION'], [{ folderId: 'f1' }, 'IDENTITY_CHANGED'], [{ revision: 3 }, 'STALE_REVISION'],
      [{ entries: [{ ...reply.entries[0], relPath: ['..'] }] }, 'UNSUPPORTED_VERSION'],
    ] as const) {
      invokeMock.mockResolvedValueOnce({ ...reply, ...patch })
      await expect(hubTodoTargets(session, query)).rejects.toEqual({ code })
    }
    invokeMock.mockResolvedValueOnce({ ...reply, stableId: 'obj', relPath: ['替换.txt'], kind: 'file' })
    await expect(hubTargetResolve(session, { ...query, kind: 'file', selector: { by: 'entry', relPath: ['合同.txt'] } }))
      .rejects.toEqual({ code: 'IDENTITY_CHANGED' })
  })

  it('画布保存带原始空间、修订及操作号，拒绝跨空间和无效修订回执', async () => {
    const guard = { spaceId: 'alpha', expectedRevision: 5, operationId: 'canvas-1' }
    const canvasMeta = { nodeStyles: {}, hiddenExts: [], topics: [], freeCards: [], links: [] }
    invokeMock.mockResolvedValueOnce({ ...mockState, spaceId: 'beta', revision: 6 })
    await expect(hubProjectCanvasMetaSave(session, 'p1', canvasMeta, guard)).rejects.toEqual({ code: 'STALE_SESSION' })
    expect(invokeMock).toHaveBeenCalledWith('hub_project_canvas_meta_save', {
      version: 1, session, projectId: 'p1', canvasMeta, guard,
    })
    invokeMock.mockResolvedValueOnce({ ...mockState, spaceId: 'alpha', revision: -1 })
    await expect(hubTodoUpsert(session, { title: 'X' }, guard)).rejects.toEqual({ code: 'UNSUPPORTED_VERSION' })
  })

  it('拒绝未携带原修订凭据的便签转待办请求',async()=>{
    // @ts-expect-error 模拟仍按旧接口调用的 JS 客户端。
    await expect(hubNoteToTodo(session,'n1')).rejects.toEqual({code:'INVALID_INPUT'})
    expect(invokeMock).not.toHaveBeenCalled()
  })

  it('invokes all 31 commands matching Rust hub_commands.rs 1-to-1', async () => {
    invokeMock.mockResolvedValue(mockState)

    // 1
    await hubStateRead(session)
    expect(invokeMock).toHaveBeenLastCalledWith('hub_state_read', { version: 1, session })

    // 2 (maps convenience ownerName/participants into members)
    await hubProjectCreate(session, { name: '新项目', ownerName: '李工', participants: ['王工'] })
    expect(invokeMock).toHaveBeenLastCalledWith('hub_project_create', {
      version: 1,
      session,
      input: {
        name: '新项目',
        members: [
          { id: '', name: '李工', role: 'owner', note: '' },
          { id: '', name: '王工', role: 'participant', note: '' },
        ],
      },
    })

    // 3 (passes projectId + normalized input; supports both overload styles)
    const projectGuard = { spaceId: mockState.spaceId, expectedRevision: 4, operationId: 'edit' }
    await hubProjectUpdate(session, { id: 'p1', progress: 80, clearDueDate: true }, projectGuard)
    expect(invokeMock).toHaveBeenLastCalledWith('hub_project_update', {
      guard: projectGuard,
      version: 1,
      session,
      projectId: 'p1',
      input: { progress: 80, dueDate: null },
    })

    // 4
    const removalGuard = { ...projectGuard, expectedRevision: 5, operationId: 'remove' }
    await hubProjectDelete(session, 'p1', removalGuard)
    expect(invokeMock).toHaveBeenLastCalledWith('hub_project_delete', {
      guard: removalGuard,
      version: 1,
      session,
      projectId: 'p1',
    })

    // 5
    await hubProjectTouch(session, 'p1')
    expect(invokeMock).toHaveBeenLastCalledWith('hub_project_touch', {
      version: 1,
      session,
      projectId: 'p1',
    })

    // 6
    await hubProjectLinkFolder(session, 'p1', 'linked')
    expect(invokeMock).toHaveBeenLastCalledWith('hub_project_link_folder', {
      version: 1,
      session,
      projectId: 'p1',
      kind: 'linked',
    })

    // 7
    invokeMock.mockResolvedValueOnce({ token: 'tok-1', displayPath: '/Projects' })
    const parentPick = await hubPickParentFolder(session)
    expect(parentPick).toEqual({ token: 'tok-1', displayPath: '/Projects' })
    expect(invokeMock).toHaveBeenLastCalledWith('hub_pick_parent_folder', {
      version: 1,
      session,
    })

    // 8
    await hubProjectCreateFolder(session, 'p1', 'tok-1', '项目A', ['01 计划', '02 过程材料'])
    expect(invokeMock).toHaveBeenLastCalledWith('hub_project_create_folder', {
      version: 1,
      session,
      projectId: 'p1',
      parentToken: 'tok-1',
      folderName: '项目A',
      subfolders: ['01 计划', '02 过程材料'],
    })

    // 9
    await hubProjectUnlinkFolder(session, 'p1', 'f1')
    expect(invokeMock).toHaveBeenLastCalledWith('hub_project_unlink_folder', {
      version: 1,
      session,
      projectId: 'p1',
      folderId: 'f1',
    })

    // 10
    invokeMock.mockResolvedValueOnce({
      git: null,
      storageHint: 'project',
      cursor: 'cur-1',
      breadcrumbs: ['项目A'],
      entries: [],
      page: 1,
      hasNext: false,
    })
    const folderPage = await hubProjectOpenFolder(session, 'p1', 'f1')
    expect(folderPage.cursor).toBe('cur-1')
    expect(invokeMock).toHaveBeenLastCalledWith('hub_project_open_folder', {
      version: 1,
      session,
      projectId: 'p1',
      folderId: 'f1',
    })

    // 11
    const guard = { spaceId: 'default', expectedRevision: 0, operationId: 'todo-1' }
    await hubTodoUpsert(session, { title: '核对清单', priority: 'high', clearDueDate: true }, guard)
    expect(invokeMock).toHaveBeenLastCalledWith('hub_todo_upsert', {
      version: 1,
      session,
      guard,
      input: { title: '核对清单', priority: 'high', dueDate: null },
    })

    // 12
    const deletion = { spaceId: 'default', expectedRevision: 1, operationId: 'delete-1' }
    await hubTodoDelete(session, 't1', deletion)
    expect(invokeMock).toHaveBeenLastCalledWith('hub_todo_delete', {
      version: 1,
      session,
      todoId: 't1',
      guard: deletion,
    })

    // 13
    await hubNoteUpsert(session, { content: '临时灵感', color: 'mint' }, guard)
    expect(invokeMock).toHaveBeenLastCalledWith('hub_note_upsert', {
      version: 1,
      session,
      input: { content: '临时灵感', color: 'mint' }, guard,
    })

    // 14
    await hubNoteDelete(session, 'n1', deletion)
    expect(invokeMock).toHaveBeenLastCalledWith('hub_note_delete', {
      version: 1,
      session,
      noteId: 'n1', guard: deletion,
    })

    // 15
    const conversion = { ...guard, operationId:'note-convert-1' }
    await hubNoteToTodo(session, 'n1', 'p1', '2026-12-30', 'high', conversion)
    expect(invokeMock).toHaveBeenLastCalledWith('hub_note_to_todo', {
      version: 1,
      session,
      noteId: 'n1',
      guard: conversion,
      projectId: 'p1',
      dueDate: '2026-12-30',
      priority: 'high',
    })

    const kb = {spaceId:mockState.spaceId, expectedRevision:1, operationId:'write'}
    // 16
    await hubKnowledgeUpsert(session, {
      title: '架构笔记',
      content: '# 概述',
      saveVersionLabel: 'v1.0',
    }, kb)
    expect(invokeMock).toHaveBeenLastCalledWith('hub_knowledge_upsert', {
      guard: kb, version: 1,
      session,
      input: { title: '架构笔记', content: '# 概述', saveVersion: true, versionLabel: 'v1.0' },
    })

    // 17
    await hubKnowledgeTrash(session, 'k1', false, kb)
    expect(invokeMock).toHaveBeenLastCalledWith('hub_knowledge_trash', {
      guard: kb, version: 1,
      session,
      pageId: 'k1',
      restore: false,
    })

    // 18
    await hubKnowledgeDelete(session, 'k1', kb)
    expect(invokeMock).toHaveBeenLastCalledWith('hub_knowledge_delete', {
      guard: kb, version: 1,
      session,
      pageId: 'k1',
    })

    // 19
    await hubKnowledgeRestoreVersion(session, 'k1', 'v1', kb)
    expect(invokeMock).toHaveBeenLastCalledWith('hub_knowledge_restore_version', {
      guard: kb, version: 1,
      session,
      pageId: 'k1',
      versionId: 'v1',
    })

    // 20
    await hubLibraryTypeUpsert(session, { name: '施工规范', subcategories: ['机电'] })
    expect(invokeMock).toHaveBeenLastCalledWith('hub_library_type_upsert', {
      version: 1,
      session,
      input: { name: '施工规范', subcategories: ['机电'] },
    })

    // 21
    const libraryGuard = { ...guard, operationId: 'library-1' }
    await hubLibraryItemUpsert(session, { title: 'GB 50016', typeId: 'type-standards' }, libraryGuard)
    expect(invokeMock).toHaveBeenLastCalledWith('hub_library_item_upsert', {
      version: 1,
      session,
      guard: libraryGuard, input: { title: 'GB 50016', typeId: 'type-standards' },
    })

    // 22
    const removeItem = { ...guard, operationId: 'library-2' }
    await hubLibraryItemDelete(session, 'lib1', removeItem)
    expect(invokeMock).toHaveBeenLastCalledWith('hub_library_item_delete', {
      guard: removeItem,
      version: 1,
      session,
      itemId: 'lib1',
    })

    // 23
    invokeMock.mockResolvedValueOnce(null)
    expect(await hubLibraryAttachFile(session, 'lib1', 'managed_copy')).toBeNull()
    expect(invokeMock).toHaveBeenLastCalledWith('hub_library_attach_file', {
      version: 1,
      session,
      itemId: 'lib1',
      storageMode: 'managed_copy',
    })

    // 24
    await hubSeedSamples(session, 'knowledge')
    expect(invokeMock).toHaveBeenLastCalledWith('hub_seed_samples', {
      version: 1,
      session,
    })

    // 25
    const updatePrefs = { spaceId: mockState.spaceId, expectedRevision: mockState.revision, operationId: 'prefs-op' }
    await hubPrefsSave(session, mockState.prefs, updatePrefs)
    expect(invokeMock).toHaveBeenLastCalledWith('hub_prefs_save', {
      version: 1,
      session,
      prefs: mockState.prefs,
      guard: updatePrefs,
    })

    // 26 (returns HubBackupRecord directly!)
    invokeMock.mockResolvedValueOnce({
      id: 'bak-1',
      filename: 'bak-1.json',
      sizeBytes: 1024,
      createdAt: 1_766_300_000_000,
    })
    const bak = await hubBackupCreate(session, 'manual')
    expect(bak.id).toBe('bak-1')
    expect(invokeMock).toHaveBeenLastCalledWith('hub_backup_create', {
      version: 1,
      session,
      label: 'manual',
    })

    // 27
    await hubBackupRestore(session, 'bak-1')
    expect(invokeMock).toHaveBeenLastCalledWith('hub_backup_restore', {
      version: 1,
      session,
      backupId: 'bak-1',
    })

    // 28
    invokeMock.mockResolvedValueOnce({
      displayPath: 'pkg-2026',
      encrypted: true,
      incremental: false,
      dataSha256: 'abc123',
      counts: { projects: 1, todos: 2, notes: 0, knowledgePages: 1, libraryItems: 0 },
      options: {
        includeKnowledgeAttachments: false,
        includeLibraryFiles: true,
        includeKnowledgeHistory: true,
        includeProjectFolders: true,
      },
      bundledLibraryFiles: 1,
      bundledProjectFiles: 3,
      bundledFiles: 4,
    })
    const exported = await hubPackageExport(session, {
      includeKnowledgeAttachments: false,
      includeLibraryFiles: true,
      includeKnowledgeHistory: true,
      includeProjectFolders: true,
      passphrase: 'secret',
    })
    expect(exported?.encrypted).toBe(true)
    expect(exported?.bundledFiles).toBe(4)
    expect(invokeMock).toHaveBeenLastCalledWith('hub_package_export', {
      version: 1,
      session,
      options: {
        includeKnowledgeAttachments: false,
        includeLibraryFiles: true,
        includeKnowledgeHistory: true,
        includeProjectFolders: true,
        passphrase: 'secret',
      },
    })

    // 29
    invokeMock.mockResolvedValueOnce({
      backupId: 'bak-pre',
      counts: { projects: 1, todos: 2, notes: 0, knowledgePages: 1, libraryItems: 0 },
      state: mockState,
    })
    const imported = await hubPackageImport(session, 'secret')
    expect(imported?.backupId).toBe('bak-pre')
    expect(invokeMock).toHaveBeenLastCalledWith('hub_package_import', {
      version: 1,
      session,
      passphrase: 'secret',
    })

    // 30
    await hubImportLegacyProject(session)
    expect(invokeMock).toHaveBeenLastCalledWith('hub_import_legacy_project', {
      version: 1,
      session,
    })

    // 31
    invokeMock.mockResolvedValueOnce({ displayPath: 'projects.csv', bytesWritten: 128 })
    const csvReply = await hubExportCsv(session, 'projects.csv', 'a,b\r\n1,2')
    expect(csvReply).toEqual({ displayPath: 'projects.csv', bytesWritten: 128 })
    expect(invokeMock).toHaveBeenLastCalledWith('hub_export_csv', {
      version: 1,
      session,
      defaultName: 'projects.csv',
      content: 'a,b\r\n1,2',
    })

    expect(invokeMock).toHaveBeenCalledTimes(31)
  })

  it('项目更新、移除和恢复都拒绝其他空间回执', async () => {
    const guard = {spaceId: 'alpha', expectedRevision: 1, operationId: 'edit'}
    invokeMock.mockResolvedValue(mockState)
    await expect(hubProjectUpdate(session, 'p', {color:null}, guard)).rejects.toEqual({code:'STALE_SESSION'})
    await expect(hubProjectDelete(session, 'p', guard)).rejects.toEqual({code:'STALE_SESSION'})
    await expect(hubProjectRestore(session, 'p', guard)).rejects.toEqual({code:'STALE_SESSION'})
  })

  it('supports explicit (session, projectId, patch) overload on hubProjectUpdate', async () => {
    invokeMock.mockResolvedValueOnce(mockState)
    const projectGuard = { spaceId: mockState.spaceId, expectedRevision: 2, operationId: 'pin' }
    await hubProjectUpdate(session, 'p9', { pinned: true }, projectGuard)
    expect(invokeMock).toHaveBeenLastCalledWith('hub_project_update', {
      guard: projectGuard,
      version: 1,
      session,
      projectId: 'p9',
      input: { pinned: true },
    })
  })

  it('rejects state responses with an unsupported protocol version', async () => {
    invokeMock.mockResolvedValueOnce({ ...mockState, version: 2 })
    await expect(hubStateRead(session)).rejects.toEqual({ code: 'UNSUPPORTED_VERSION' })
  })

  it('forwards default HubPackageExportOptions booleans when only passphrase or string is supplied', async () => {
    invokeMock.mockResolvedValueOnce(null)
    await hubPackageExport(session, 'only-pass')
    expect(invokeMock).toHaveBeenLastCalledWith('hub_package_export', {
      version: 1,
      session,
      options: {
        includeKnowledgeAttachments: true,
        includeLibraryFiles: true,
        includeKnowledgeHistory: false,
        includeProjectFolders: false,
        passphrase: 'only-pass',
      },
    })
  })
})
