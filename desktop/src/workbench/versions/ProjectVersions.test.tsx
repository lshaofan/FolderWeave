// @vitest-environment jsdom
import { act, cleanup, fireEvent, render, screen, within } from '@testing-library/react'
import { afterEach, expect, it, vi } from 'vitest'
import type { VersionAction } from '../../bridge/versions'
import type { HubState } from '../../bridge/hub'
import { readProjectVersions, type ContinuationRecord } from '../../bridge/hubVersions'
import { ProjectVersions } from './ProjectVersions'
import { change, click, fixture, send } from '../canvasFixture'

vi.mock('@tauri-apps/api/core', () => ({ invoke: vi.fn() }))
afterEach(() => { cleanup(); send.mockReset() })
const files = ['方案 V1.pdf', '方案 V2.docx', '方案最终稿.dwg', '补充.xlsx'].map((name, n) => ({
  stableId: 'abcd'[n]!, folderId: n < 2 ? 'f1' : 'f2', relPath: [name], catalogRevision: n < 2 ? 'left' : 'right',
  modifiedMs: n * 1000 + 1000, size: n * 100,
}))
const proposal = { name: '方案', members: ['a', 'b', 'c'], reasons: ['name', 'version', 'date', 'draft', 'revision', 'final'] }
function group() {
  return { id: 'g', name: '方案', source: 'hub', members: ['c', 'a', 'b'], timeline: ['a', 'b', 'c'],
    memberStatus: {} as Record<string, string>, finalId: null as string | null, deliveryId: null as string | null, finalAvailable: false, conflict: false,
    continuations: [] as ContinuationRecord[],
    history: [] as { from: string | null; to: string | null; atMs: number }[] }
}
function setup(groups: ReturnType<typeof group>[] = []) {
  const { mount, meta } = fixture()
  const original = send.getMockImplementation()!
  const view = { spaceId: 's', projectId: 'p', revision: 1, files: [...files], groups, suggestions: groups.length ? [] : [proposal],
    unavailable: [] as { folderId: string; code: string }[] }
  const calls = () => send.mock.calls.filter(([cmd]) => cmd === 'hub_versions_edit')
  const opts = { fail: '' }
  send.mockImplementation(async (cmd, args) => {
    if (cmd === 'hub_versions_cancel') return true
    if (cmd === 'hub_versions_read') {
      const { jobId, offset } = (args as { query: { jobId: string; offset: number } }).query
      return { ...structuredClone(view), jobId, generation: 'gen', offset, nextOffset: null }
    }
    if (cmd !== 'hub_versions_edit') return original(cmd, args)
    if (opts.fail) throw { code: opts.fail }
    const { action } = (args as { input: { action: VersionAction } }).input
    if (action.op === 'create') {
      view.groups = [{ ...group(), name: action.name, members: action.members, timeline: action.members }]
      view.suggestions = []
    } else {
      const g = view.groups[0]!
      if (action.op === 'setFinal') {
        g.history.push({ from: g.finalId, to: action.recordId, atMs: 1000 })
        g.finalId = g.deliveryId = action.recordId
        g.finalAvailable = !!g.deliveryId
      } else {
        g.members = action.op === 'add' ? g.members.concat(action.members) : g.members.filter(id => id !== action.recordId)
        g.timeline = g.members
      }
    }
    view.revision++
    return { ...await original('hub_state_read', {}) as HubState, revision: view.revision }
  })
  const open = async (mode: 'organize' | 'readOnly' = 'organize') => {
    await mount(mode)
    click('版本组')
  }
  return { open, view, calls, opts, meta }
}

it('建议仅预览，逐项剔除和跨根补选，确认带原修订及精确目录凭据，最终稿不自动定稿', async () => {
  const { open, calls } = setup()
  await open()
  await screen.findByText('核对建议')
  expect(send.mock.calls.find(([cmd]) => cmd === 'hub_versions_read')?.[1]).toEqual({
    version: 1, session: 'session', query: { spaceId: 's', projectId: 'p', expectedRevision: 1, jobId: expect.any(String), offset: 0 },
  })
  expect(screen.getByText(/主名相同.*版本号.*日期.*初稿.*修改稿.*最终稿/)).toBeTruthy()
  click('核对建议')
  fireEvent.click(screen.getByLabelText('f1 / 方案 V2.docx'))
  fireEvent.click(screen.getByLabelText('f2 / 补充.xlsx'))
  expect(calls()).toHaveLength(0)
  await act(async () => { click('确认组版') })
  expect(calls()).toHaveLength(1)
  expect(calls()[0]?.[1]).toEqual({
    version: 1, session: 'session', guard: { spaceId: 's', expectedRevision: 1, operationId: expect.any(String) },
    input: { projectId: 'p', action: { op: 'create', name: '方案', members: ['a', 'c', 'd'] },
      selections: ['a', 'c', 'd'].map(stableId => ({ stableId, folderId: stableId === 'a' ? 'f1' : 'f2',
        catalogRevision: stableId === 'a' ? 'left' : 'right' })) },
  })
  expect(screen.getByText('未指定定稿')).toBeTruthy()
  expect(screen.getByRole('button', { name: '展开 方案' }).getAttribute('aria-expanded')).toBe('false')
  expect(document.body.innerHTML).not.toContain('方案最终稿.dwg')
})

it('从版本组选定真实续写分支，核对截止日和两次交付后分别另存 Word 与 PDF', async () => {
  const { open } = setup([{ ...group(), continuations: [
    { baseId: 'a', recordId: 'b', reason: '自审', feedbackSource: '', atMs: 1780100000000 },
    { baseId: 'b', recordId: 'c', reason: '复核', feedbackSource: '', atMs: 1780200000000 },
  ] }])
  const original = send.getMockImplementation()!
  const preview = 'hub_process_report_preview'
  const save = 'hub_process_report_export'
  let cancel = true
  const calls = (command: string) => send.mock.calls.filter(([name]) => name === command).map(([, args]) => args)
  send.mockImplementation(async (command, args) => {
    if (command === 'hub_activity_today') return { today: '2026-05-31' }
    if (command === preview) return { previewId: 'reviewed', count: 7, deliveryCount: 2,
      lines: ['分支过程记录', '05-06 初稿', '05-08 实交', '05-10 实交'], suggestedName: '分支过程记录-2026-05-30' }
    if (command === save) {
      if (cancel) { cancel = false; throw { code: 'CANCELLED' } }
      return { saved: true, fileName: '记录.' + (args as { input: { format: string } }).input.format }
    }
    return original(command, args)
  })
  await open()
  fireEvent.click(await screen.findByRole('button', { name: '展开 方案' }))
  click('分支过程记录')
  expect(screen.getByRole('heading', { name: '分支过程记录' })).toBeTruthy()
  const end = screen.getByLabelText('分支终点')
  expect(within(end).getAllByRole('option').map(option => option.getAttribute('value'))).not.toContain('a')
  fireEvent.change(end, { target: { value: 'b' } })
  await screen.findByDisplayValue('2026-05-31')
  change('截止日期', '2026-05-30')
  expect(calls(save)).toHaveLength(0)
  click('生成预览')
  expect(await screen.findByText('05-08 实交')).toBeTruthy()
  expect(screen.getByText('7 个版本 · 2 次交付')).toBeTruthy()
  expect(calls(preview)).toEqual([{ version: 1, session: 'session', query: {
    spaceId: 's', projectId: 'p', expectedRevision: 1, groupId: 'g', endId: 'b', cutoff: '2026-05-30',
    includeReasons: false, includeRecipients: false, includeChanges: false, includePaths: false,
  } }])
  click('另存 Word')
  expect(await screen.findByText('已取消另存。')).toBeTruthy()
  expect(screen.getByText('05-08 实交')).toBeTruthy()
  click('另存 Word')
  expect(await screen.findByText('已另存 记录.docx')).toBeTruthy()
  click('另存 PDF')
  expect(await screen.findByText('已另存 记录.pdf')).toBeTruthy()
  expect(calls(save)).toEqual(['docx', 'docx', 'pdf'].map(format => ({ version: 1, session: 'session',
    input: { previewId: 'reviewed', format }, guard: { spaceId: 's', expectedRevision: 1, operationId: expect.any(String) },
  })))
  const [cancelled, word, pdf] = calls(save) as { guard: { operationId: string } }[]
  expect(cancelled?.guard.operationId).toBe(word?.guard.operationId)
  expect(word?.guard.operationId).not.toBe(pdf?.guard.operationId)
  fireEvent.click(screen.getByLabelText('显示相对路径'))
  expect(screen.queryByText('05-08 实交')).toBeNull()
  expect(screen.queryByRole('button', { name: '另存 PDF' })).toBeNull()
  click('生成预览')
  expect(await screen.findByText('05-08 实交')).toBeTruthy()
  expect(calls(preview)[1]).toMatchObject({ query: { includePaths: true, includeReasons: false } })
})

it('只读能审阅分支，目录身份切换时舍弃正在返回的旧过程与名称', async () => {
  const { view } = setup([{ ...group(), continuations: [
    { baseId: 'a', recordId: 'b', reason: '阶段校核', feedbackSource: '', atMs: 1780100000000 },
  ] }])
  const original = send.getMockImplementation()!
  const state = await original('hub_state_read', {}) as HubState
  const makePreview = (id: number) => ({ previewId: 'review-' + id, count: 2, deliveryCount: 0,
    lines: ['旧证据 ' + id], suggestedName: '过程记录' })
  let queries = 0
  let finish!: () => void
  send.mockImplementation(async (command, args) => {
    if (command === 'hub_activity_today') return { today: '2026-05-31' }
    if (command === 'hub_process_report_preview') {
      if (++queries === 1) return makePreview(1)
      return new Promise(resolve => { finish = () => resolve(makePreview(2)) })
    }
    return original(command, args)
  })
  const page = (epoch: number) => <ProjectVersions zh busy={false} blocked={false} readOnly save={async () => false}
    session="session" revision={view.revision} spaceId="s" project={state.projects[0]!} epoch={epoch}
    onBack={vi.fn()} onStale={vi.fn()} onExpired={vi.fn()} />
  const app = render(page(1))
  fireEvent.click(await screen.findByRole('button', { name: '展开 方案' }))
  click('分支过程记录')
  await screen.findByDisplayValue('2026-05-31')
  click('生成预览')
  expect(await screen.findByText('旧证据 1')).toBeTruthy()
  expect(screen.getByText('当前工作台为只读。')).toBeTruthy()
  expect(screen.queryByRole('button', { name: '另存 Word' })).toBeNull()
  await act(async () => { click('生成预览') })
  expect(queries).toBe(2)
  app.rerender(page(2))
  await act(async () => { finish() })
  expect(screen.getByRole('alert').textContent).toMatch(/分支或资料已变化/)
  expect(screen.queryByText(/旧证据|方案/)).toBeNull()
  expect(screen.queryByRole('button', { name: /另存/ })).toBeNull()
})

it('初始和宿主拒绝后，外发分支表单仅以续写标识区分终点，回到本地仍可浏览原名', async () => {
  const groupName = '组名私密哨兵'
  const fileName = '终点私密哨兵.docx'
  const { open, view, meta } = setup([{ ...group(), name: groupName, continuations: [
    { baseId: 'a', recordId: 'b', reason: '自审', feedbackSource: '', atMs: 1780100000000 },
    { baseId: 'b', recordId: 'c', reason: '复核', feedbackSource: '', atMs: 1780200000000 },
  ] }])
  view.files = view.files.map(file => file.stableId === 'b' ? { ...file, relPath: [fileName] } : file)
  meta().nodeStyles['target:b'] = {
    visibility: 'private', hidden: false, pinned: false, note: '', color: null, versionStatus: null, sortMode: null,
  }
  const original = send.getMockImplementation()!
  send.mockImplementation(async (command, args) => {
    if (command === 'hub_activity_today') return { today: '2026-05-31' }
    if (command === 'hub_process_report_preview') throw { code: 'PROCESS_UNAVAILABLE', message: fileName }
    return original(command, args)
  })
  await open()
  fireEvent.click(await screen.findByRole('button', { name: '展开 ' + groupName }))
  const timeline = screen.getByRole('list', { name: '版本时间线' })
  expect(within(timeline).getAllByRole('listitem')[1]?.textContent).toContain(fileName)
  click('分支过程记录')
  const form = screen.getByRole('region', { name: '分支过程记录' })
  expect(form.textContent).not.toContain(groupName)
  expect(form.textContent).not.toContain(fileName)
  expect(within(form).getAllByRole('option').map(option => option.textContent)).toEqual([
    expect.stringMatching(/续写.*#B$/), expect.stringMatching(/续写.*#C$/),
  ])
  change('分支终点', 'b')
  await screen.findByDisplayValue('2026-05-31')
  click('生成预览')
  expect((await screen.findByRole('alert')).textContent).toContain('分支证据暂不可核实')
  expect(form.textContent).not.toContain(groupName)
  expect(form.textContent).not.toContain(fileName)
  expect(send.mock.calls.find(([command]) => command === 'hub_process_report_preview')?.[1]).toMatchObject({ query: { endId: 'b' } })
  click('返回版本组')
  await screen.findByRole('button', { name: '收起 ' + groupName })
  const local = within(screen.getByRole('list', { name: '版本时间线' })).getAllByRole('listitem')[1]!
  expect(within(local).getByText(/续写.*#B$/)).toBeTruthy()
  expect(within(local).getByText(fileName)).toBeTruthy()
})

it('两个同名终点刷新后按文件修改日换序，续写标识和默认终点不对调', async () => {
  const { open, view } = setup([{ ...group(), continuations: [
    { baseId: 'a', recordId: 'b', reason: '分支乙', feedbackSource: '', atMs: 1780100000000 },
    { baseId: 'a', recordId: 'c', reason: '分支丙', feedbackSource: '', atMs: 1780100000000 },
  ] }])
  view.files = view.files.map(file => ['b', 'c'].includes(file.stableId) ? { ...file, relPath: ['同名稿.docx'] } : file)
  const original = send.getMockImplementation()!
  send.mockImplementation(async (command, args) => command === 'hub_activity_today' ? { today: '2026-05-31' } : original(command, args))
  await open()
  fireEvent.click(await screen.findByRole('button', { name: '展开 方案' }))
  click('分支过程记录')
  let select = screen.getByLabelText<HTMLSelectElement>('分支终点')
  const originalOptions = Array.from(select.options, option => [option.value, option.textContent])
  expect(select.value).toBe('c')
  click('返回版本组')
  await screen.findByRole('button', { name: '收起 方案' })
  view.groups[0]!.timeline = ['a', 'c', 'b']
  view.groups[0]!.continuations.reverse()
  click('刷新版本')
  await screen.findByRole('button', { name: '收起 方案' })
  const rows = within(screen.getByRole('list', { name: '版本时间线' })).getAllByRole('listitem')
  expect(rows[1]?.textContent).toContain('f2')
  expect(rows[2]?.textContent).toContain('f1')
  click('分支过程记录')
  select = screen.getByLabelText<HTMLSelectElement>('分支终点')
  expect(Array.from(select.options, option => [option.value, option.textContent])).toEqual(originalOptions)
  expect(select.value).toBe('c')
})

it('忽略建议不落盘，仍可手工跨目录组版，选取时搜索不丢勾选', async () => {
  const { open, calls } = setup()
  await open()
  await screen.findByText('忽略建议')
  click('忽略建议')
  expect(screen.queryByText('核对建议')).toBeNull()
  click('手动组版')
  change('版本组名称', '手工')
  fireEvent.click(screen.getByLabelText('f1 / 方案 V1.pdf'))
  change('查找文件', '补充')
  fireEvent.click(screen.getByLabelText('f2 / 补充.xlsx'))
  expect(calls()).toHaveLength(0)
  await act(async () => { click('确认组版') })
  expect(calls()[0]?.[1]).toMatchObject({ input: { action: { op: 'create', name: '手工', members: ['a', 'd'] } } })
})

it('宿主时间线顺序，指定、切换、取消定稿都要确认，历史随修订刷新', async () => {
  const { open, calls } = setup([group()])
  await open()
  fireEvent.click(await screen.findByRole('button', { name: '展开 方案' }))
  const rows = within(screen.getByRole('list', { name: '版本时间线' })).getAllByRole('listitem')
  expect(rows.map(row => row.querySelector('strong')?.textContent)).toEqual(['方案 V1.pdf', '方案 V2.docx', '方案最终稿.dwg'])
  fireEvent.click(screen.getByLabelText('设为定稿 f1 / 方案 V1.pdf'))
  expect(calls()).toHaveLength(0)
  await act(async () => { click('确认定稿') })
  expect(calls()[0]?.[1]).toMatchObject({ input: { action: { op: 'setFinal', groupId: 'g', recordId: 'a' },
    selections: [{ stableId: 'a', folderId: 'f1', catalogRevision: 'left' }] } })
  fireEvent.click(screen.getByLabelText('设为定稿 f2 / 方案最终稿.dwg'))
  expect(calls()).toHaveLength(1)
  await act(async () => { click('确认换稿') })
  expect(calls()[1]?.[1]).toMatchObject({ guard: { expectedRevision: 2 }, input: { action: { recordId: 'c' } } })
  expect(screen.getByText('定稿记录 · 2')).toBeTruthy()
  click('取消定稿')
  expect(calls()).toHaveLength(2)
  await act(async () => { click('确认取消定稿') })
  expect(calls()[2]?.[1]).toMatchObject({ input: { action: { recordId: null }, selections: [] } })
  expect(screen.getByText('未指定定稿')).toBeTruthy()
  expect(screen.getByText('定稿记录 · 3')).toBeTruthy()
  click('追加成员')
  fireEvent.click(screen.getByLabelText('f2 / 补充.xlsx'))
  await act(async () => { click('确认追加') })
  expect(calls()[3]?.[1]).toMatchObject({ input: { action: { op: 'add', groupId: 'g', members: ['d'] } } })
  click('移出版本组 f2 / 补充.xlsx')
  await act(async () => { click('确认移出') })
  expect(calls()[4]?.[1]).toMatchObject({ input: { action: { op: 'remove', groupId: 'g', recordId: 'd' }, selections: [] } })
})

it('同路径替代不继承定稿，拒绝在原生组和只读模式编辑，冲突不可交付', async () => {
  const { open, view, calls } = setup([
    { ...group(), source: 'project', conflict: true, finalId: 'a', finalAvailable: true },
    { ...group(), id: 'local', name: '保密原件', members: ['missing', 'd'], timeline: ['d', 'missing'], finalId: 'missing' },
  ])
  view.files.push({ ...files[0]!, stableId: 'replacement', relPath: ['保密原件.pdf'] })
  await open('readOnly')
  expect(await screen.findByText('目录版本组 · 只读')).toBeTruthy()
  expect(screen.getByText('组版冲突，暂不可交付')).toBeTruthy()
  expect(screen.getByText('定稿暂不可核实，暂不可交付')).toBeTruthy()
  click('展开 版本组 2')
  expect(screen.getByText('文件暂不可核实 2')).toBeTruthy()
  expect(document.body.innerHTML).not.toMatch(/定稿缺失|失联文件|文件失联/)
  expect(document.body.innerHTML).not.toContain('保密原件')
  click('展开 方案')
  expect(within(screen.getByRole('list', { name: '版本时间线' })).queryByRole('radio')).toBeNull()
  expect(screen.queryByText('手动组版')).toBeNull()
  expect(screen.queryByText('追加成员')).toBeNull()
  expect(calls()).toHaveLength(0)
})

it('旧窗口提交过期时遮蔽路径，只保留手填组名，明确刷新前不能继续提交', async () => {
  const { open, opts, calls } = setup()
  await open()
  fireEvent.click(await screen.findByText('核对建议'))
  change('版本组名称', '待核对')
  opts.fail = 'STALE_REVISION'
  await act(async () => { click('确认组版') })
  expect(calls()).toHaveLength(1)
  expect(screen.getByDisplayValue('待核对')).toBeTruthy()
  expect(screen.getByText('刷新工作台')).toBeTruthy()
  expect(screen.queryByText('确认组版')).toBeNull()
  expect(document.body.innerHTML).not.toContain('方案最终稿.dwg')
})

it('撤权事件立刻卸下旧候选，在途读取过期后不能恢复文件名或自动组名', async () => {
  const { open, view } = setup()
  await open()
  await screen.findByText('核对建议')
  const delayed = structuredClone(view)
  let finish: (() => void) | undefined
  const previous = send.getMockImplementation()!
  send.mockImplementation(async (cmd, args) => {
    if (cmd !== 'hub_versions_read' || finish) return previous(cmd, args)
    const query = (args as { query: { jobId: string } }).query
    return new Promise(resolve => { finish = () => resolve({ ...delayed, jobId: query.jobId, generation: 'old', offset: 0, nextOffset: null }) })
  })
  await act(async () => { click('刷新版本') })
  view.files = view.files.filter(f => f.folderId === 'f1')
  view.suggestions = []
  view.unavailable.push({ folderId: 'f2', code: 'ACCESS_DENIED' })
  await act(async () => { window.dispatchEvent(new Event('folderweave-hub-roots-changed')) })
  await act(async () => { finish!() })
  expect(screen.getByText(/目录授权失效/)).toBeTruthy()
  expect(screen.queryByText('核对建议')).toBeNull()
  click('手动组版')
  expect(document.body.innerHTML).not.toContain('方案最终稿.dwg')
  expect(screen.queryByLabelText('f2 / 补充.xlsx')).toBeNull()
})

it('拒绝旧授权写入后可复制手填组名，失效预填和路径消失，刷新后重新选择文件', async () => {
  const { open, opts } = setup()
  await open()
  fireEvent.click(await screen.findByText('核对建议'))
  change('版本组名称', '手填名称')
  opts.fail = 'ACCESS_DENIED'
  await act(async () => { click('确认组版') })
  expect(screen.getByDisplayValue('手填名称')).toBeTruthy()
  expect(document.body.innerHTML).not.toContain('方案最终稿.dwg')
  expect(screen.queryByText('确认组版')).toBeNull()
  await act(async () => { click('刷新版本') })
  expect(screen.getByDisplayValue('手填名称')).toBeTruthy()
  expect(screen.getByText('已选 0 份', { exact: false })).toBeTruthy()
  expect((screen.getByRole('button', { name: '确认组版' }) as HTMLButtonElement).disabled).toBe(true)
})

it('其他项目即使返回同名文件也不能进入候选，目录原生组在整理模式仍只读', async () => {
  const { open, view, calls } = setup([{ ...group(), source: 'project' }])
  await open()
  fireEvent.click(await screen.findByRole('button', { name: '展开 方案' }))
  expect(screen.queryByRole('radio', { name: /设为定稿/ })).toBeNull()
  expect(screen.queryByText('移出组')).toBeNull()
  expect(screen.queryByText('追加成员')).toBeNull()
  view.projectId = 'foreign'
  click('刷新版本')
  await screen.findByText(/无法核实版本/)
  expect(document.body.innerHTML).not.toContain('方案最终稿.dwg')
  expect(calls()).toHaveLength(0)
})

it('手动组版先收到新版状态、后收到保存成功时，关闭跨修订已重挂的表单并显示折叠组', async () => {
  const { view } = setup()
  const state = await send('hub_state_read', {}) as HubState
  let complete!: (ok: boolean) => void
  const save = vi.fn(() => new Promise<boolean>(resolve => { complete = resolve }))
  const page = () => <ProjectVersions zh busy={false} blocked={false} readOnly={false} save={save} session="session"
    revision={view.revision} spaceId="s" project={state.projects[0]!} epoch={0}
    onBack={vi.fn()} onStale={vi.fn()} onExpired={vi.fn()} />
  const app = render(page())
  fireEvent.click(await screen.findByText('忽略建议'))
  click('手动组版')
  change('版本组名称', '手工')
  fireEvent.click(screen.getByLabelText('f1 / 方案 V1.pdf'))
  fireEvent.click(screen.getByLabelText('f2 / 补充.xlsx'))
  click('确认组版')
  expect(save).toHaveBeenCalledOnce()
  view.revision++
  view.groups = [{ ...group(), name: '手工', members: ['a', 'd'], timeline: ['a', 'd'] }]
  view.suggestions = []
  await act(async () => { app.rerender(page()) })
  await act(async () => { complete(true) })
  expect(screen.queryByLabelText('版本组名称')).toBeNull()
  expect(screen.getByRole('button', { name: '展开 手工' }).getAttribute('aria-expanded')).toBe('false')
})

it('不可用目录按错误码区分原因，不展示旧名或未知错误正文', async () => {
  const { view, open } = setup()
  view.files = []
  view.suggestions = []
  view.unavailable = ['VOLUME_OFFLINE', 'ACCESS_DENIED', 'IDENTITY_CHANGED', 'READ_FAILED', '机密错误'].map((code, i) =>
    ({ folderId: 'f' + (i + 1), code }))
  await open()
  await screen.findByText(/目录离线/)
  expect(screen.getByText(/目录授权失效/)).toBeTruthy()
  expect(screen.getByText(/目录身份暂不可核实/)).toBeTruthy()
  expect(screen.getByText(/读取目录失败/)).toBeTruthy()
  expect(document.body.textContent).not.toMatch(/f1|f2|机密错误/)
})

it.each([
  { finalId: 'd', deliveryId: 'd', finalAvailable: true },
  { finalId: 'a', deliveryId: 'd', finalAvailable: true },
  { finalId: 'a', deliveryId: 'b', finalAvailable: true },
  { finalId: 'a', deliveryId: 'a', finalAvailable: false },
  { finalId: 'a', deliveryId: 'a', finalAvailable: true, conflict: true },
])('拒绝组外或未核实交付身份 %o', async invalid => {
  setup([{ ...group(), ...invalid }])
  await expect(readProjectVersions('session', { projectId: 'p', spaceId: 's', expectedRevision: 1, jobId: 'job' }))
    .rejects.toMatchObject({ code: 'IDENTITY_CHANGED' })
})

it.each([
  ['missing', '文件失联', '定稿失联，暂不可交付'],
  ['review', '身份有歧义', '定稿身份有歧义，暂不可交付'],
] as const)('按成员身份区分 %s，折叠、历史和清除确认均不泄露旧名', async (status, member, summary) => {
  const { open, view, calls } = setup([{ ...group(), name: '原始保密名称', finalId: 'b',
    memberStatus: { b: status }, history: [{ from: null, to: 'b', atMs: 1000 }] }])
  view.files = view.files.filter(file => file.stableId === 'a')
  await open()
  expect(await screen.findByText(summary)).toBeTruthy()
  click('展开 版本组 1')
  const timeline = within(screen.getByRole('list', { name: '版本时间线' }))
  const rows = timeline.getAllByRole('listitem')
  expect(within(rows[1]!).getByText(member + ' 2')).toBeTruthy()
  expect((within(rows[1]!).getByRole('radio') as HTMLInputElement).disabled).toBe(true)
  expect(within(rows[2]!).getByText('文件暂不可核实 3')).toBeTruthy()
  expect(screen.getByText('无 → ' + member)).toBeTruthy()
  expect(document.querySelector('.version-final')).toBeNull()
  click('取消定稿')
  expect(screen.getByText(member + ' → 无')).toBeTruthy()
  expect(document.body.innerHTML).not.toMatch(/原始保密名称|方案 V2.docx|方案最终稿.dwg/)
  expect(calls()).toHaveLength(0)
})

it.each([
  ['outside', 'review'],
  ['b', 'incorrect'],
  ['a', 'missing'],
] as const)('拒绝越界、非法及与已核实文件冲突的成员状态 %s = %s', async (id, status) => {
  const { view } = setup([{ ...group(), memberStatus: { [id]: status }, finalId: 'a', finalAvailable: true, deliveryId: 'a' }])
  view.files = [files[0]!]
  await expect(readProjectVersions('session', { spaceId: 's', projectId: 'p', expectedRevision: 1, jobId: 'job' }))
    .rejects.toMatchObject({ code: 'IDENTITY_CHANGED' })
})
