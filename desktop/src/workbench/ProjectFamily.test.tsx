// @vitest-environment jsdom
import { act, cleanup, fireEvent, screen, waitFor } from '@testing-library/react'
import { afterEach, expect, it, vi } from 'vitest'
import { fixture, send, click, change } from './canvasFixture'
import type { HubState } from '../bridge/hub'
import { progressBasis } from './ProjectFields'

vi.mock('@tauri-apps/api/core', () => ({ invoke: vi.fn() }))
afterEach(() => {
  cleanup()
  send.mockReset()
  vi.restoreAllMocks()
})
const calls = (cmd = 'hub_project_relation') => send.mock.calls.filter(([op]) => op === cmd).map(([, args]) => args)
async function setup(parent = false, mode: 'organize' | 'readOnly' = 'organize') {
  const { mount } = fixture()
  const original = send.getMockImplementation()!
  let state = (await original('hub_state_read', {})) as HubState
  const source = state.projects[0]!
  Object.assign(source, { department: '设计院', location: '杭州', color: '#123456' })
  state.projects.push({
    ...source,
    id: 'child',
    name: '南区工程',
    folders: [],
    ...(parent ? { parentId: 'p' } : {}),
  })
  const options = { error: '' }
  send.mockImplementation(async (cmd, args) => {
    if (cmd === 'hub_project_relation') {
      if (options.error) throw { code: options.error }
      const { input } = args as { input: { op: string; projectId?: string; name?: string } }
      const id = input.projectId ?? 'new'
      const projects =
        input.op === 'create'
          ? [...state.projects, { ...source, id, name: input.name!, parentId: 'p', folders: [] }]
          : state.projects.map((p) =>
              p.id === id ? { ...p, parentId: input.op === 'detach' ? undefined : 'p' } : p,
            )
      state = { ...state, projects, revision: state.revision + 1, relatedProjectId: id } as HubState
      return state
    }
    if (cmd === 'hub_project_public') return { items: [] }
    if (cmd === 'hub_state_read' || cmd === 'hub_project_touch') return state
    return original(cmd, args)
  })
  await mount(mode)
  return { options, state }
}
it('从画布创建子项目仅提交勾选属性，提交后按子项目 ID 进入独立层级', async () => {
  await setup()
  click('子项目')
  click('新建子项目')
  change('子项目名称', '  西区工程  ')
  fireEvent.click(screen.getByLabelText('地点'))
  click('创建并关联')
  await waitFor(() =>
    expect(calls()[0]).toEqual({
      version: 1,
      session: 'session',
      guard: { spaceId: 's', expectedRevision: 1, operationId: expect.any(String) },
      input: {
        op: 'create',
        parentId: 'p',
        name: '西区工程',
        inherit: { department: false, location: true, members: false },
      },
    }),
  )
  expect(await screen.findByRole('button', { name: '查看层级 · 西区工程' })).toBeTruthy()
  expect(calls('hub_project_create')).toHaveLength(0)
})
it('关联已有项目时环拒绝保留选择，成功后拆出须确认且不移动目录', async () => {
  const { options } = await setup()
  options.error = 'PROJECT_CYCLE'
  click('子项目')
  click('关联已有项目')
  change('选择已有项目', 'child')
  fireEvent.click(screen.getByLabelText('人员'))
  click('确认关联')
  await screen.findByText(/不能形成循环/)
  expect((screen.getByLabelText('选择已有项目') as HTMLSelectElement).value).toBe('child')
  options.error = ''
  click('确认关联')
  await screen.findByRole('button', { name: '拆出' })
  expect(calls()[1]).toMatchObject({
    input: { op: 'attach', parentId: 'p', projectId: 'child', inherit: { members: true } },
  })
  const ask = vi.spyOn(window, 'confirm').mockReturnValueOnce(false).mockReturnValueOnce(true)
  click('拆出')
  expect(calls()).toHaveLength(2)
  click('拆出')
  expect(ask.mock.calls[0]?.[0]).toMatch(/不移动/)
  await waitFor(() =>
    expect(calls()[2]).toMatchObject({
      input: { op: 'detach', parentId: 'p', projectId: 'child' },
      guard: { expectedRevision: 2 },
    }),
  )
  expect(calls('hub_project_unlink_folder')).toHaveLength(0)
})
it('卡片双击与 Enter 展开和收拢直接子项目，筛选命中子项时仍可见', async () => {
  await setup(true)
  fireEvent.click(screen.getAllByRole('button', { name: /^项目/ })[0]!)
  const card = document.querySelector('.hub-proj-card')!
  expect(card).toBeTruthy()
  expect(document.querySelectorAll('.hub-proj-card')).toHaveLength(1)
  fireEvent.doubleClick(card)
  expect(document.querySelectorAll('.hub-proj-card')).toHaveLength(2)
  fireEvent.keyDown(card, { key: 'Enter' })
  expect(document.querySelectorAll('.hub-proj-card')).toHaveLength(1)
  fireEvent.change(
    document.querySelector('.hub-page input[type="search"]') ?? screen.getByPlaceholderText(/搜索名称/),
    { target: { value: '南区工程' } },
  )
  expect(document.querySelector('.hub-proj-card')?.textContent).toContain('南区工程')
})
it('子项目汇总依据在英文中也使用实际数目', async () => {
  const { state } = await setup()
  expect(
    progressBasis(
      {
        ...state.projects[0]!,
        progressMode: 'bySubprojects',
        progressBasis: '按子项目计算：汇总 2 个子项目（加权进度 45%）',
        progress: 45,
      },
      false,
    ),
  ).toMatch(/2 subprojects.*45%/)
})

const parentFile = {
  spaceId: 's',
  revision: 1,
  kind: 'file',
  projectId: 'p',
  folderId: 'f1',
  relPath: ['定稿.txt'],
  catalogRevision: 'catalog',
  stableId: 'final',
}
const sharedItem = {
  id: 'public',
  mode: 'follow',
  groupId: 'g',
  groupName: '公共图纸',
  status: 'available',
  target: parentFile,
}
const preview = {
  folderId: 'f1',
  relPath: ['定稿.txt'],
  kind: 'text',
  name: '定稿.txt',
  ext: 'txt',
  text: '已核实正文',
  pages: [],
  rows: [],
  warnings: [],
  archiveEntries: [],
  sizeBytes: 6,
}
async function publicView(
  readOnly = false,
  items: object[] = [sharedItem],
  load: () => Promise<unknown> = async () => preview,
  duplicateRoots = false,
) {
  const { state } = await setup(true, readOnly ? 'readOnly' : 'organize')
  if (duplicateRoots)
    state.projects[0]!.folders.forEach((folder) => {
      folder.name = '资料'
    })
  const original = send.getMockImplementation()!
  send.mockImplementation(async (cmd, args) => {
    if (cmd === 'hub_project_public') return { items }
    if (cmd === 'hub_project_file_preview') return load()
    return original(cmd, args)
  })
  click('子项目')
  click('查看层级 · 南区工程')
  await screen.findByText('公共资料')
}
it('子项目只读预览使用直属父项目和目录凭据，不提供外部打开和编辑', async () => {
  await publicView(true)
  fireEvent.click(await screen.findByRole('button', { name: '只读查看' }))
  await screen.findByText(/已核实正文/)
  expect(calls('hub_project_public')[0]).toEqual({
    version: 1,
    session: 'session',
    query: { spaceId: 's', projectId: 'child', expectedRevision: 1 },
  })
  expect(calls('hub_project_file_preview').at(-1)).toEqual({
    version: 1,
    session: 'session',
    projectId: 'p',
    folderId: 'f1',
    relPath: ['定稿.txt'],
    proof: { stableId: 'final', catalogRevision: 'catalog', expectedRevision: 1, spaceId: 's' },
  })
  expect(screen.queryByText('移除引用')).toBeNull()
  expect(screen.queryByText('新建子项目')).toBeNull()
  expect(screen.queryByTitle('用本机默认应用打开')).toBeNull()
})
it('共享失联、无定稿、冲突或跨项目回包，禁显示旧路径和可操作预览', async () => {
  await publicView(
    false,
    ['noFinal', 'conflict', 'unavailable', 'available'].map((status, i) => ({
      ...sharedItem,
      status,
      id: 'r' + i,
      target: { ...parentFile, projectId: 'foreign' },
    })),
  )
  await screen.findByText('定稿缺失')
  expect(screen.getByText('版本冲突')).toBeTruthy()
  expect(screen.queryByText(/定稿.txt|公共图纸/)).toBeNull()
  expect(screen.queryByText('只读查看')).toBeNull()
})
it('撤权时立即清除临时预览，晚回到的正文不再显示', async () => {
  let finish!: (value: unknown) => void
  await publicView(
    false,
    [sharedItem],
    () =>
      new Promise((resolve) => {
        finish = resolve
      }),
  )
  fireEvent.click(await screen.findByRole('button', { name: '只读查看' }))
  await waitFor(() => expect(finish).toBeTypeOf('function'))
  const original = send.getMockImplementation()!
  send.mockImplementation(async (cmd, args) =>
    cmd === 'hub_project_public'
      ? { items: [{ ...sharedItem, status: 'unavailable', target: null }] }
      : original(cmd, args),
  )
  await act(async () => {
    window.dispatchEvent(new Event('folderweave-hub-roots-changed'))
    finish(preview)
  })
  await waitFor(() => expect(screen.queryByText(/定稿.txt|公共图纸|已核实正文/)).toBeNull())
})
it.each(['follow', 'fixed'])('共享 %s 传入所选的已核实版本，跟随只使用当时定稿', async (mode) => {
  await setup(true)
  const original = send.getMockImplementation()!
  send.mockImplementation(async (cmd, args) => {
    if (cmd === 'hub_versions_read') {
      const { query } = args as { query: { jobId: string } }
      return {
        jobId: query.jobId,
        revision: 1,
        spaceId: 's',
        projectId: 'p',
        generation: 'gen',
        offset: 0,
        nextOffset: null,
        files: ['old', 'final'].map((stableId) => ({
          folderId: 'f1',
          stableId,
          catalogRevision: 'cat',
          relPath: [stableId + '.txt'],
        })),
        groups: [
          {
            id: 'g',
            name: '图纸',
            members: ['old', 'final'],
            timeline: ['old', 'final'],
            source: 'hub',
            finalId: 'final',
            history: [],
            conflict: false,
            finalAvailable: true,
            deliveryId: 'final',
          },
        ],
        suggestions: [],
        unavailable: [],
      }
    }
    return original(cmd, args)
  })
  click('子项目')
  click('共享版本')
  await screen.findByRole('option', { name: '图纸 #g' })
  change('版本组', 'g')
  if (mode === 'fixed') {
    fireEvent.click(screen.getByLabelText('固定版本'))
    change('选择版本', 'old')
  }
  click('确认共享')
  await waitFor(() =>
    expect(calls()[0]).toMatchObject({
      input: {
        op: 'share',
        parentId: 'p',
        projectId: 'child',
        groupId: 'g',
        mode,
        stableId: mode === 'fixed' ? 'old' : 'final',
        folderId: 'f1',
        catalogRevision: 'cat',
      },
      guard: { expectedRevision: 1 },
    }),
  )
})
it('其他窗口换稿时先撤下正文与旧文件名，跟随项切换，固定项保持原件', async () => {
  const fixed = {
    ...sharedItem,
    id: 'fixed',
    mode: 'fixed',
    target: { ...parentFile, stableId: 'old', relPath: ['保留.txt'] },
  }
  await publicView(false, [sharedItem, fixed])
  fireEvent.click((await screen.findAllByRole('button', { name: '只读查看' }))[0]!)
  await screen.findByText(/已核实正文/)
  const original = send.getMockImplementation()!
  const state = (await original('hub_state_read', {})) as HubState
  let done!: (state: HubState) => void
  send.mockImplementation(async (cmd, args) => {
    if (cmd === 'hub_state_read')
      return new Promise((resolve) => {
        done = resolve
      })
    if (cmd === 'hub_project_public')
      return {
        items: [
          { ...sharedItem, target: { ...parentFile, revision: 2, stableId: 'new', relPath: ['下一版.txt'] } },
          { ...fixed, target: { ...fixed.target, revision: 2 } },
        ],
      }
    return original(cmd, args)
  })
  act(() => {
    window.dispatchEvent(new Event('folderweave-hub-public-changed'))
  })
  expect(screen.queryByText(/定稿.txt|已核实正文/)).toBeNull()
  await act(async () => done({ ...state, revision: 2 }))
  await screen.findByText(/下一版.txt/)
  expect(screen.getByText(/保留.txt/)).toBeTruthy()
  expect(calls('hub_project_public').at(-1)).toMatchObject({ query: { expectedRevision: 2, projectId: 'child' } })
  expect(calls('hub_project_file_preview')).toHaveLength(1)
})
it('取消移除公共引用无写入，确认只移除所选引用', async () => {
  await publicView()
  const button = await screen.findByRole('button', { name: '移除引用' })
  vi.spyOn(window, 'confirm').mockReturnValueOnce(false).mockReturnValueOnce(true)
  fireEvent.click(button)
  expect(calls()).toHaveLength(0)
  fireEvent.click(button)
  await waitFor(() =>
    expect(calls()[0]).toMatchObject({
      input: { op: 'unshare', parentId: 'p', projectId: 'child', id: 'public' },
      guard: { expectedRevision: 1 },
    }),
  )
  expect(calls('hub_project_item_trash')).toHaveLength(0)
})
it('预览身份不一致时立即撤下整份读取结果，不提供按路径重试', async () => {
  await publicView(false, [sharedItem], async () => ({ ...preview, relPath: ['不同文件.txt'] }))
  fireEvent.click(await screen.findByRole('button', { name: '只读查看' }))
  await screen.findByText(/公共资料无法核实/)
  expect(screen.queryByText(/已核实正文|不同文件.txt|定稿.txt/)).toBeNull()
  expect(calls('hub_project_file_preview')).toHaveLength(1)
})
it('另窗修改关系后旧建项目草稿保留，不能以新修订直接提交', async () => {
  const { state } = await setup()
  click('子项目')
  click('新建子项目')
  change('子项目名称', '老修订上的输入')
  const original = send.getMockImplementation()!
  send.mockImplementation(async (cmd, args) =>
    cmd === 'hub_state_read' ? { ...state, revision: 5 } : original(cmd, args),
  )
  await act(async () => {
    window.dispatchEvent(new Event('folderweave-hub-public-changed'))
  })
  expect(screen.getByDisplayValue('老修订上的输入')).toBeTruthy()
  expect((screen.getByRole('button', { name: '创建并关联' }) as HTMLButtonElement).disabled).toBe(true)
  expect(calls()).toHaveLength(0)
})
it('画布中的地点按编辑开始时的工作台修订保存', async () => {
  await setup()
  const input = screen.getByLabelText('地点')
  fireEvent.change(input, { target: { value: '  总院  ' } })
  fireEvent.blur(input)
  await waitFor(() =>
    expect(calls('hub_project_update')[0]).toMatchObject({
      projectId: 'p',
      input: { location: '总院' },
      guard: { expectedRevision: 1 },
    }),
  )
})
it('同组同名根的固定稿沿用父版本序号，移除确认与实际选择完全一致', async () => {
  const fixed = { ...sharedItem, mode: 'fixed' }
  const second = { ...fixed, id: 'second', target: { ...parentFile, folderId: 'f2', stableId: 'second-original' } }
  await publicView(false, [second, fixed], undefined, true)
  const buttons = await screen.findAllByRole('button', { name: '移除引用' })
  expect(buttons[0]!.closest('.family-item')!.textContent).toContain('资料 #2 / 定稿.txt')
  expect(buttons[1]!.closest('.family-item')!.textContent).toContain('资料 #1 / 定稿.txt')
  const ask = vi.spyOn(window, 'confirm').mockReturnValueOnce(false).mockReturnValueOnce(true)
  fireEvent.click(buttons[1]!)
  expect(ask.mock.calls[0]?.[0]).toContain('资料 #1 / 定稿.txt')
  expect(calls()).toHaveLength(0)
  fireEvent.click(buttons[0]!)
  expect(ask.mock.calls[1]?.[0]).toMatch(/固定版本 · 公共图纸.*资料 #2 \/ 定稿.txt/s)
  await waitFor(() => expect(calls()[0]).toMatchObject({ input: { op: 'unshare', id: 'second' } }))
})
it('同名组按组消歧，失联时列表和移除确认中均不使用旧组名或旧文件名', async () => {
  const other = {
    ...sharedItem,
    id: 'b',
    groupId: 'g2',
    target: { ...parentFile, folderId: 'f2', stableId: 'another' },
  }
  const lost = {
    ...sharedItem,
    id: 'lost',
    groupId: 'private',
    groupName: '原敏感组',
    status: 'unavailable',
    target: { ...parentFile, relPath: ['未授权.txt'] },
  }
  await publicView(false, [sharedItem, other, lost])
  const buttons = await screen.findAllByRole('button', { name: '移除引用' })
  expect(buttons[0]!.closest('.family-item')!.textContent).toContain('公共图纸 #g')
  expect(buttons[1]!.closest('.family-item')!.textContent).toContain('公共图纸 #g2')
  const ask = vi.spyOn(window, 'confirm').mockReturnValue(false)
  fireEvent.click(buttons[1]!)
  expect(ask.mock.calls[0]?.[0]).toContain('公共图纸 #g2')
  fireEvent.click(buttons[2]!)
  expect(ask.mock.calls[1]?.[0]).toContain('原件暂不可核实')
  expect(ask.mock.calls[1]?.[0]).not.toMatch(/原敏感组|未授权.txt/)
  expect(document.body.innerHTML).not.toMatch(/原敏感组|未授权.txt/)
  expect(calls()).toHaveLength(0)
})
it('反向共享两个同名组，父子和移除确认使用同一组标识，保留名称自带的 #1', async () => {
  const { state } = await setup(true)
  const parent = state.projects[0]!
  parent.folders.forEach((folder) => {
    folder.name = '工程'
  })
  parent.folders.push({ ...parent.folders[0]!, id: 'f3', name: '工程 #1' })
  const original = send.getMockImplementation()!
  const ids = ['group-aaa111', 'group-bbb222']
  const files = parent.folders.map(({ id }, i) => ({
    ...parentFile,
    folderId: id,
    stableId: 'file-' + i,
  }))
  const groups = ids.map((id, i) => ({
    id,
    name: '公共图纸',
    members: i ? ['file-1'] : ['file-0', 'file-2'],
    timeline: i ? ['file-1'] : ['file-0', 'file-2'],
    source: 'hub',
    finalId: 'file-' + i,
    deliveryId: 'file-' + i,
    history: [],
    conflict: false,
    finalAvailable: true,
  }))
  send.mockImplementation(async (cmd, args) => {
    if (cmd === 'hub_versions_read')
      return {
        jobId: (args as { query: { jobId: string } }).query.jobId,
        revision: 1,
        spaceId: 's',
        projectId: 'p',
        generation: 'gen',
        offset: 0,
        nextOffset: null,
        files,
        groups,
        suggestions: [],
        unavailable: [],
      }
    if (cmd === 'hub_project_public')
      return {
        items: [1, 0, 2].map((i) => ({
          ...sharedItem,
          id: 'ref-' + i,
          mode: 'fixed',
          groupId: ids[i % 2],
          target: files[i],
        })),
      }
    if (cmd === 'hub_project_file_preview') return { ...preview, folderId: 'f2' }
    return original(cmd, args)
  })
  click('子项目')
  click('共享版本')
  const pick = (await screen.findByLabelText('版本组')) as HTMLSelectElement
  const labels = Array.from(pick.options)
    .slice(1)
    .map((o) => o.textContent!)
  expect(new Set(labels).size).toBe(2)
  change('版本组', ids[0]!)
  fireEvent.click(screen.getByLabelText('固定版本'))
  const fixed = screen.getByLabelText('选择版本') as HTMLSelectElement
  const roots = Array.from(fixed.options)
    .filter((o) => o.value)
    .map((o) => o.textContent!)
  expect(new Set(roots).size).toBe(2)
  expect(roots[1]).toBe('工程 #1 / 定稿.txt')
  change('版本组', ids[1]!)
  const second = fixed.options[1]!.textContent!
  expect(new Set([...roots, second]).size).toBe(3)
  click('取消')
  click('查看层级 · 南区工程')
  const buttons = await screen.findAllByRole('button', { name: '移除引用' })
  const ask = vi.spyOn(window, 'confirm').mockReturnValue(false)
  for (const [index, detail] of [second, ...roots].entries()) {
    const row = buttons[index]!.closest('.family-item')!
    const label = labels[index === 0 ? 1 : 0]!
    expect(row.textContent).toContain(label)
    expect(row.textContent).toContain(detail)
    fireEvent.click(buttons[index]!)
    expect(ask.mock.calls.at(-1)?.[0]).toContain(label + '\n' + detail)
  }
  fireEvent.click(screen.getAllByRole('button', { name: '只读查看' })[0]!)
  await screen.findByText(/已核实正文/)
  expect(document.querySelector('.family-preview-label')?.textContent).toContain(labels[1] + ' · ' + second)
  expect(calls('hub_project_file_preview').at(-1)).toMatchObject({ folderId: 'f2', proof: { stableId: 'file-1' } })
  expect(calls()).toHaveLength(0)
})
