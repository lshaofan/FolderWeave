// @vitest-environment jsdom
import { act, cleanup, fireEvent, render, screen, waitFor, within } from '@testing-library/react'
import { afterEach, expect, it, vi } from 'vitest'
import type { HubState } from '../bridge/hub'
import { HubShell } from './HubShell'
import { change, click, fixture, send } from './canvasFixture'

vi.mock('@tauri-apps/api/core', () => ({ invoke: vi.fn() }))
afterEach(() => { cleanup(); send.mockReset() })

const preview = 'hub_annual_ledger_preview'
const save = 'hub_annual_ledger_export'
const register = 'hub_annual_review_register'
const calls = (command: string) => send.mock.calls.filter(([name]) => name === command).map(([, args]) => args)
const sheets = [
  { kind: 'projects', name: '项目', columns: ['项目序号', '项目名称', '项目编号', '项目类型', '阶段', '开始日期', '截止日期', '进度'],
    count: 1, rows: [['P001', '边界项目', '=2+3', '', '进行中', '2025-12-31', '2026-02-01', '35%']] },
  { kind: 'reviews', name: '审查', columns: ['项目序号', '项目名称', '审查序号', '审查名称', '阶段', '计划日期', '意见数', '已解决', '未解决'],
    count: 1, rows: [['P001', '边界项目', 'R001', '未完成审查', '评审', '2026-01-01', '2', '1', '1']] },
  { kind: 'contacts', name: '联系人', columns: ['项目序号', '项目名称', '人员序号', '单位', '职位', '项目角色', '项目负责人'],
    count: 1, rows: [['P001', '边界项目', 'C001', '合成单位', '经办', '负责人、复核', '否']] },
]

function setup(readOnly = false) {
  fixture()
  const prior = send.getMockImplementation()!
  let activeSpace = 's'
  let session = 'session'
  let language: 'zh' | 'en' = 'zh'
  let app: ReturnType<typeof render>
  const onExpired = vi.fn()
  const controls = { revision: 1, projectCount: 1, previewError: '', saveError: '', registerError: '', extendsScope: false,
    release: undefined as Promise<void> | undefined, registration: undefined as Promise<void> | undefined,
    stateRead: undefined as Promise<void> | undefined, projectCreatedAt: 0, extraProjects: 0, result: sheets }
  send.mockImplementation(async (command, args) => {
    if (command === 'hub_state_read') {
      await controls.stateRead
      const state = structuredClone(await prior(command, args)) as HubState
      state.spaceId = activeSpace
      state.revision = controls.revision
      state.projects[0]!.createdAt = controls.projectCreatedAt
      state.projects.push({ ...state.projects[0]!, id: 'same-name', folders: [], startDate: '2025-12-31', dueDate: '2026-12-31' })
      for (let index = 1; index <= controls.extraProjects; index++) {
        state.projects.push({ ...state.projects[0]!, id: 'extra-' + index, name: '增补项目 ' + index, folders: [] })
      }
      return state
    }
    if (command === preview) {
      const { query } = args as { query: { sheets: string[]; year: number } }
      await controls.release
      if (controls.previewError) throw { code: controls.previewError, message: '绝密错误哨兵' }
      return { previewId: 'reviewed-' + calls(preview).length, year: query.year, projectCount: controls.projectCount,
        sheets: controls.result.filter(sheet => query.sheets.includes(sheet.kind)),
        warnings: ['PRIVATE_FIELDS_EXCLUDED', 'CHECK_FREE_TEXT', ...(query.sheets.includes('contacts') ? ['CONTACTS_ANONYMIZED'] : []),
          ...(controls.extendsScope && query.year === 2027 && query.sheets.includes('reviews') ? ['REVIEW_EXTENDS_SCOPE'] : [])],
        suggestedName: `年度台账-${query.year}.xlsx` }
    }
    if (command === save) {
      if (controls.saveError) throw { code: controls.saveError }
      return { saved: true, fileName: '已核对.xlsx' }
    }
    if (command === register) {
      const { input } = args as { input: { title: string; stage: string; scheduledDate: string; initialComment?: string } }
      await controls.registration
      if (controls.registerError) throw { code: controls.registerError, message: '宿主敏感哨兵' }
      controls.result = controls.result.map(sheet => sheet.kind === 'reviews' ? { ...sheet, count: 1,
        rows: [['P001', '边界项目', 'R001', input.title, input.stage, input.scheduledDate,
          input.initialComment ? '1' : '0', '0', input.initialComment ? '1' : '0']] } : sheet)
      return { reviewId: 'registered-review', commentId: input.initialComment ? 'registered-comment' : null }
    }
    return prior(command, args)
  })
  const shell = () => <HubShell host={{ protocol: 1, version: 'test', capabilities: ['hub'] }}
      workspace={{ session, activeId: activeSpace, mode: readOnly ? 'readOnly' : 'organize', spaces: [{ id: activeSpace, name: activeSpace }] }}
      language={language} restoreFocus={false} themePrefs={{ activeTheme: 'su_bai', followSystem: false, density: 'comfortable',
        highContrast: false, reducedMotion: false, installedThemeName: null }}
      onThemeChange={vi.fn()} onWorkspaceChange={vi.fn()} onToggleLanguage={toggleLanguage} onExpired={onExpired}
      onOpenFolderPage={vi.fn()} onOpenLegacySuite={vi.fn()} onOpenSpaceFile={vi.fn()} />
  function toggleLanguage() { language = language === 'zh' ? 'en' : 'zh'; app.rerender(shell()) }
  async function enterLedger() {
    await screen.findAllByTitle('档案项目')
    fireEvent.click(screen.getAllByRole('button', { name: /^项目/ })[0]!)
    click('年度 Excel 台账')
    return within(screen.getByRole('region', { name: '年度 Excel 台账' }))
  }
  async function open() { app = render(shell()); return enterLedger() }
  async function switchSpace(id: string) { activeSpace = id; app.rerender(shell()); return enterLedger() }
  async function renewSession() { session = 'renewed-session'; app.rerender(shell()); return enterLedger() }
  return { open, controls, switchSpace, renewSession, onExpired }
}

it('收集箱读回期间切换界面语言，原读取正常收尾并允许保存登记草稿', async () => {
  const { open, controls } = setup()
  await open()
  click('登记审查')
  change('项目', 'p')
  change('审查标题', '切换语言保留的场次')
  change('审查阶段', '复审')
  change('计划日期', '2026-05-04')
  change('送审版号（手填）', 'A-03')
  change('首条意见（可选）', '等待读取完成后保存')

  let ready!: () => void
  controls.stateRead = new Promise(resolve => { ready = resolve })
  controls.revision++
  const readsBefore = calls('hub_state_read').length
  await act(async () => { window.dispatchEvent(new Event('folderweave-hub-inbox-changed')) })
  expect(screen.getByRole<HTMLButtonElement>('button', { name: '保存审查' }).disabled).toBe(true)
  click('换一套外观')
  fireEvent.click(screen.getByRole('menuitem', { name: 'Switch to English' }))
  const saveReview = screen.getByRole<HTMLButtonElement>('button', { name: 'Save review' })
  expect(saveReview.disabled).toBe(true)
  expect(screen.getByDisplayValue('等待读取完成后保存')).toBeTruthy()
  await act(async () => { ready() })
  await waitFor(() => expect(saveReview.disabled).toBe(false))
  expect(calls('hub_state_read')).toHaveLength(readsBefore + 1)
  click('Save review')
  expect(await screen.findByText('Review registered.')).toBeTruthy()
  expect(calls(register)).toMatchObject([{ input: { title: '切换语言保留的场次', initialComment: '等待读取完成后保存' },
    guard: { expectedRevision: 2 } }])
})

it('第二页的最后一个项目移除后回到有效页，并保留仍存在的项目选择', async () => {
  const { open, controls } = setup()
  controls.extraProjects = 23
  const page = await open()
  fireEvent.click(page.getByRole('checkbox', { name: '档案项目 #1' }))
  click('下一页')
  fireEvent.click(page.getByRole('checkbox', { name: '增补项目 23' }))
  expect(page.queryByRole('checkbox', { name: '档案项目 #1' })).toBeNull()
  controls.extraProjects = 22
  controls.revision++
  await act(async () => { window.dispatchEvent(new Event('folderweave-hub-inbox-changed')) })
  expect((await page.findByRole<HTMLInputElement>('checkbox', { name: '档案项目 #1' })).checked).toBe(true)
  expect(page.getByRole('checkbox', { name: '增补项目 22' })).toBeTruthy()
  expect(page.queryByRole('checkbox', { name: '增补项目 23' })).toBeNull()
  expect(page.queryByRole('button', { name: '下一页' })).toBeNull()
  expect(page.getByText('已选 1 / 24 个项目')).toBeTruthy()
  click('生成预览')
  expect(await page.findByRole('cell', { name: '=2+3' })).toBeTruthy()
  expect(calls(preview)).toMatchObject([{ query: { expectedRevision: 2, projectIds: ['p'] } }])
})

it.each(['根授权', '会话'] as const)('%s变化后旧收集箱读取失败不解除新视图权限', async scope => {
  const { open, controls, renewSession, onExpired } = setup()
  await open()
  let rejectOld!: (reason: unknown) => void
  controls.stateRead = new Promise((_resolve, reject) => { rejectOld = reject })
  await act(async () => { window.dispatchEvent(new Event('folderweave-hub-inbox-changed')) })
  expect(screen.queryByRole('button', { name: '生成预览' })).toBeNull()

  controls.stateRead = undefined
  controls.revision++
  if (scope === '根授权') {
    await act(async () => { window.dispatchEvent(new Event('folderweave-hub-roots-changed')) })
  } else await renewSession()
  await screen.findByRole('button', { name: '生成预览' })
  await act(async () => { rejectOld({ code: 'STALE_SESSION' }) })
  expect(onExpired).not.toHaveBeenCalled()
  fireEvent.click(screen.getByRole('checkbox', { name: '档案项目 #1' }))
  click('生成预览')
  expect(await screen.findByRole('cell', { name: '=2+3' })).toBeTruthy()
  expect(calls(preview)).toMatchObject([{ session: scope === '会话' ? 'renewed-session' : 'session', query: { expectedRevision: 2 } }])
})

it('同一空间收集箱刷新保留长意见和未决请求原修订，待核实后仍以原操作号重试', async () => {
  const { open, controls } = setup()
  await open()
  fireEvent.click(screen.getByRole('checkbox', { name: '档案项目 #1' }))
  click('生成预览')
  await screen.findByRole('cell', { name: '=2+3' })
  click('登记审查')
  change('审查标题', '未决登记')
  change('审查阶段', '复审')
  change('计划日期', '2026-05-04')
  change('送审版号（手填）', 'A-02')
  const longComment = '保留手填意见。'.repeat(200)
  change('首条意见（可选）', longComment)
  controls.registerError = 'STORAGE_ERROR'
  click('保存审查')
  await screen.findByText(/未能确认登记/)
  const initial = calls(register)[0]
  expect(initial).toMatchObject({ input: { initialComment: longComment }, guard: { expectedRevision: 1 } })
  let ready!: () => void
  controls.stateRead = new Promise(resolve => { ready = resolve })
  controls.revision++
  await act(async () => { window.dispatchEvent(new Event('folderweave-hub-inbox-changed')) })
  expect(screen.getByDisplayValue(longComment)).toBeTruthy()
  expect(screen.getByRole<HTMLButtonElement>('button', { name: '保存审查' }).disabled).toBe(true)
  expect(calls(register)).toHaveLength(1)
  await act(async () => { ready() })
  expect(screen.getByDisplayValue(longComment)).toBeTruthy()
  expect(screen.getByDisplayValue('未决登记')).toBeTruthy()
  controls.registerError = ''
  click('保存审查')
  await screen.findByText('已登记审查。')
  expect(calls(register)).toEqual([initial, initial])
  expect(screen.queryByRole('cell', { name: '=2+3' })).toBeNull()
  expect(screen.queryByRole('button', { name: '另存 XLSX' })).toBeNull()
  click('生成预览')
  expect(await screen.findByRole('cell', { name: '未决登记' })).toBeTruthy()
  expect(calls(preview)[1]).toMatchObject({ query: { expectedRevision: 2, projectIds: ['p'], sheets: ['reviews'] } })
})

it('登记草稿通过命令面板跳转时须明确离开，取消后仍保留意见', async () => {
  const { open } = setup()
  await open()
  click('登记审查')
  change('首条意见（可选）', '不会跳转丢失的手填意见')
  fireEvent.keyDown(window, { metaKey: true, key: 'k' })
  const palette = within(screen.getByRole('dialog', { name: '命令面板' }))
  fireEvent.change(palette.getByLabelText('检索范围'), { target: { value: 'commands' } })
  fireEvent.change(palette.getByLabelText('搜索当前空间'), { target: { value: '设置' } })
  fireEvent.click(palette.getByText('设置'))
  fireEvent.click(await palette.findByText('取消离开'))
  expect(screen.getByDisplayValue('不会跳转丢失的手填意见')).toBeTruthy()
  expect(calls(register)).toHaveLength(0)
})

it('刷新后同号项目已换过身份时保留未决草稿，但不能按旧身份重试', async () => {
  const { open, controls } = setup()
  await open()
  click('登记审查')
  change('项目', 'p')
  change('审查标题', '旧身份登记')
  change('审查阶段', '复审')
  change('计划日期', '2026-05-04')
  change('送审版号（手填）', '重新关联前的版号')
  controls.registerError = 'STORAGE_ERROR'
  click('保存审查')
  await screen.findByText(/未能确认登记/)
  controls.revision++
  controls.projectCreatedAt = 1000
  await act(async () => { window.dispatchEvent(new Event('folderweave-hub-inbox-changed')) })
  expect(await screen.findByText(/无法核实原登记的项目/)).toBeTruthy()
  expect(screen.getByDisplayValue('旧身份登记')).toBeTruthy()
  expect(screen.getByRole<HTMLButtonElement>('button', { name: '保存审查' }).disabled).toBe(true)
  expect(calls(register)).toHaveLength(1)
})

it('空审查表可进入独立页面登记，送审版号原文和首条意见准确保存，返回后核对新年度与审查表', async () => {
  const { open, controls } = setup()
  controls.result = sheets.map(sheet => sheet.kind === 'reviews' ? { ...sheet, count: 0, rows: [] } : sheet)
  controls.extendsScope = true
  const page = await open()
  change('年度', '2026')
  fireEvent.click(page.getByRole('checkbox', { name: '档案项目 #1' }))
  fireEvent.click(page.getByRole('checkbox', { name: '审查' }))
  click('生成预览')
  await page.findByRole('cell', { name: '=2+3' })
  click('审查')
  expect(page.getByText('此工作表没有记录。')).toBeTruthy()
  click('登记审查')
  const form = within(screen.getByRole('region', { name: '登记审查' }))
  expect(screen.queryByRole('button', { name: '另存 XLSX' })).toBeNull()
  expect((form.getByRole('button', { name: '保存审查' }) as HTMLButtonElement).disabled).toBe(true)
  change('项目', 'same-name')
  change('审查标题', '施工联合审查')
  change('审查阶段', '复审')
  change('计划日期', '2027-02-03')
  change('送审版号（手填）', '外部图纸 R05')
  change('首条意见（可选）', '请复核断面')
  click('保存审查')
  expect(await screen.findByText('已登记审查。')).toBeTruthy()
  expect(calls(register)).toEqual([{ version: 1, session: 'session', input: {
    projectId: 'same-name', title: '施工联合审查', stage: '复审', scheduledDate: '2027-02-03',
    submittedSnapshotId: '外部图纸 R05', initialComment: '请复核断面',
  }, guard: { spaceId: 's', expectedRevision: 1, operationId: expect.any(String) } }])
  expect(screen.queryByRole('button', { name: '另存 XLSX' })).toBeNull()
  expect(screen.getByDisplayValue('2027')).toBeTruthy()
  click('生成预览')
  expect(await screen.findByRole('cell', { name: '施工联合审查' })).toBeTruthy()
  expect(screen.getByText(/只要有本年计划审查，也会纳入台账/)).toBeTruthy()
  expect(calls(preview)[1]).toMatchObject({ query: { year: 2027, projectIds: ['same-name'], sheets: ['reviews'] } })
})

it('拒绝早于 1970 年的计划日期，登记失败保留填写，重试同操作号且空意见不进入请求', async () => {
  const { open, controls } = setup()
  const page = await open()
  click('登记审查')
  change('项目', 'p')
  change('审查标题', '仅登记场次')
  change('审查阶段', '会签')
  change('送审版号（手填）', '预审版 v1')
  change('首条意见（可选）', '  ')
  change('计划日期', '1969-12-31')
  const form = within(screen.getByRole('region', { name: '登记审查' }))
  const submit = () => form.getByRole<HTMLButtonElement>('button', { name: '保存审查' })
  expect(submit().disabled).toBe(true)
  expect(calls(register)).toHaveLength(0)
  change('计划日期', '1970-01-01')
  controls.registerError = 'STORAGE_ERROR'
  click('保存审查')
  expect(await form.findByText(/未能确认登记/)).toBeTruthy()
  expect(form.getByDisplayValue('仅登记场次')).toBeTruthy()
  expect(form.getByDisplayValue('预审版 v1')).toBeTruthy()
  expect(form.queryByText('宿主敏感哨兵')).toBeNull()
  controls.registerError = ''
  let complete!: () => void
  controls.registration = new Promise(resolve => { complete = resolve })
  await act(async () => { fireEvent.submit(submit().closest('form')!) })
  const pending = form.getByRole<HTMLButtonElement>('button', { name: '正在保存…' })
  fireEvent.submit(pending.closest('form')!)
  expect(pending.disabled).toBe(true)
  expect(calls(register)).toHaveLength(2)
  expect(calls(register)[0]).toEqual(calls(register)[1])
  const request = calls(register)[1] as { input: Record<string, unknown> }
  expect(request.input).not.toHaveProperty('initialComment')
  await act(async () => { complete() })
  expect(await screen.findByText('已登记审查。')).toBeTruthy()
  expect(screen.getByDisplayValue('1970')).toBeTruthy()
  expect(page.queryByRole('button', { name: '另存 XLSX' })).toBeNull()
})

it('显式取消保留旧台账的范围与预览，切换空间后旧登记回执不能串入', async () => {
  const { open, controls, switchSpace } = setup()
  await open()
  change('年度', '2026')
  fireEvent.click(screen.getByRole('checkbox', { name: '档案项目 #2' }))
  click('生成预览')
  await screen.findByRole('cell', { name: '=2+3' })
  click('登记审查')
  change('审查标题', '临时内容')
  click('取消登记')
  expect(screen.getByRole('cell', { name: '=2+3' })).toBeTruthy()
  expect(screen.getByDisplayValue('2026')).toBeTruthy()
  expect(calls(register)).toHaveLength(0)

  click('登记审查')
  change('审查标题', '迟到审查')
  change('审查阶段', '待核')
  change('计划日期', '2026-05-04')
  change('送审版号（手填）', 'A-02')
  let complete!: () => void
  controls.registration = new Promise(resolve => { complete = resolve })
  await act(async () => { click('保存审查') })
  expect(calls(register)).toHaveLength(1)
  await switchSpace('second-space')
  await act(async () => { complete() })
  expect(screen.queryByText('已登记审查。')).toBeNull()
  expect(screen.queryByDisplayValue('迟到审查')).toBeNull()
  expect(screen.queryByRole('button', { name: '另存 XLSX' })).toBeNull()
})

it('从项目页选择年度与同名项目的具体身份，核对三表原文后另存 XLSX', async () => {
  const { open } = setup()
  const page = await open()
  expect(page.getByRole('heading', { name: '年度 Excel 台账' })).toBeTruthy()
  expect((page.getByRole('button', { name: '生成预览' }) as HTMLButtonElement).disabled).toBe(true)
  change('年度', '2026')
  fireEvent.click(page.getByRole('checkbox', { name: '档案项目 #2' }))
  fireEvent.click(page.getByRole('checkbox', { name: '审查' }))
  fireEvent.click(page.getByRole('checkbox', { name: '联系人' }))
  click('生成预览')
  expect(await page.findByRole('cell', { name: '=2+3' })).toBeTruthy()
  expect(page.getByRole('columnheader', { name: '截止日期' })).toBeTruthy()
  expect(page.getByText('1 个项目')).toBeTruthy()
  expect(page.getByText('1 行 · 8 列')).toBeTruthy()
  expect(calls(preview)).toEqual([{ version: 1, session: 'session', query: {
    spaceId: 's', expectedRevision: 1, year: 2026, projectIds: ['same-name'], sheets: ['projects', 'reviews', 'contacts'],
  } }])
  click('审查')
  expect(page.getByRole('cell', { name: '未完成审查' })).toBeTruthy()
  click('联系人')
  expect(page.getByRole('cell', { name: 'C001' })).toBeTruthy()
  expect(page.getByRole('columnheader', { name: '项目负责人' })).toBeTruthy()
  expect(page.getByRole('cell', { name: '负责人、复核' })).toBeTruthy()
  expect(page.getByRole('cell', { name: '否' })).toBeTruthy()
  const tabs = within(page.getByRole('group', { name: '预览工作表' }))
  expect(tabs.getByRole('button', { name: '联系人', pressed: true })).toBeTruthy()
  expect(tabs.getByRole('button', { name: '审查', pressed: false })).toBeTruthy()
  expect(page.getByText(/联系人用人员序号替代姓名/)).toBeTruthy()
  expect(calls(save)).toHaveLength(0)
  click('另存 XLSX')
  expect(await page.findByText('已另存 已核对.xlsx')).toBeTruthy()
  expect(calls(save)).toEqual([{ version: 1, session: 'session', input: { previewId: 'reviewed-1' },
    guard: { spaceId: 's', expectedRevision: 1, operationId: expect.any(String) } }])
  expect(page.queryByRole('button', { name: '另存 XLSX' })).toBeNull()
})

it('取消与目标重名保留原预览和操作号，改年度撤票，空表仍显示原列', async () => {
  const { open, controls } = setup()
  const page = await open()
  fireEvent.click(page.getByRole('checkbox', { name: '档案项目 #1' }))
  click('生成预览')
  expect(await page.findByRole('cell', { name: '=2+3' })).toBeTruthy()
  for (const [code, text] of [['CANCELLED', '已取消另存。'], ['TARGET_EXISTS', '同名文件已存在，请换一个文件名。']]) {
    controls.saveError = code!
    click('另存 XLSX')
    expect(await page.findByText(text!)).toBeTruthy()
    expect(page.getByRole('cell', { name: '=2+3' })).toBeTruthy()
  }
  const options = calls(save) as { guard: { operationId: string } }[]
  expect(options[0]?.guard.operationId).toBe(options[1]?.guard.operationId)
  change('年度', '1899')
  expect(page.queryByRole('button', { name: '另存 XLSX' })).toBeNull()
  expect((page.getByRole('button', { name: '生成预览' }) as HTMLButtonElement).disabled).toBe(true)
  controls.result = sheets.map(sheet => ({ ...sheet, count: 0, rows: [] }))
  controls.projectCount = 0
  controls.saveError = ''
  change('年度', '1900')
  click('生成预览')
  expect(await page.findByText('此工作表没有记录。')).toBeTruthy()
  expect(page.getByRole('columnheader', { name: '项目序号' })).toBeTruthy()
  expect(page.getByText('0 行 · 8 列')).toBeTruthy()
  click('另存 XLSX')
  await page.findByText('已另存 已核对.xlsx')
  expect(calls(save)[2]).toMatchObject({ input: { previewId: 'reviewed-2' } })
})

it('范围搜索保留已选项目，逐页核对审查记录时切换到当前表首行', async () => {
  const { open, controls } = setup()
  controls.result = sheets.map(sheet => sheet.kind === 'reviews' ? { ...sheet, count: 39, rows: Array.from({ length: 39 }, (_, index) =>
    ['P001', '边界项目', 'R' + (index + 1), '审查记录 ' + (index + 1), '待核', '2026-01-01', '1', '0', '1']) } : sheet)
  const page = await open()
  change('查找项目', '#1')
  click('选择匹配项目')
  change('查找项目', '#2')
  click('选择匹配项目')
  expect(page.getByText('已选 2 / 2 个项目')).toBeTruthy()
  fireEvent.click(page.getByRole('checkbox', { name: '审查' }))
  click('生成预览')
  await page.findByRole('cell', { name: '=2+3' })
  click('审查')
  expect(page.getByText('39 行 · 9 列')).toBeTruthy()
  expect(page.getByRole('cell', { name: '审查记录 35' })).toBeTruthy()
  expect(page.queryByRole('cell', { name: '审查记录 36' })).toBeNull()
  click('下一页')
  expect(page.getByRole('cell', { name: '审查记录 39' })).toBeTruthy()
  click('项目')
  click('审查')
  expect(page.getByRole('cell', { name: '审查记录 1' })).toBeTruthy()
  expect(calls(preview)[0]).toMatchObject({ query: { projectIds: ['p', 'same-name'], sheets: ['projects', 'reviews'] } })
})

it('只读允许审阅，目录修订时忽略仍在返回的预览', async () => {
  const { open, controls } = setup(true)
  const page = await open()
  expect(page.queryByRole('button', { name: '登记审查' })).toBeNull()
  fireEvent.click(page.getByRole('checkbox', { name: '档案项目 #1' }))
  click('生成预览')
  expect(await page.findByRole('cell', { name: '=2+3' })).toBeTruthy()
  expect(page.getByText('当前工作台为只读。')).toBeTruthy()
  expect(page.queryByRole('button', { name: '另存 XLSX' })).toBeNull()
  let complete!: () => void
  controls.release = new Promise(resolve => { complete = resolve })
  await act(async () => { click('生成预览') })
  expect(calls(preview)).toHaveLength(2)
  controls.revision++
  await act(async () => { window.dispatchEvent(new Event('folderweave-hub-roots-changed')) })
  await act(async () => { complete() })
  expect(screen.queryByRole('cell', { name: '=2+3' })).toBeNull()
  expect(screen.queryByRole('button', { name: '另存 XLSX' })).toBeNull()
  expect(calls(save)).toHaveLength(0)
})

it('异常的列宽预览和宿主容量拒绝不开放另存，也不显示错误正文', async () => {
  const { open, controls } = setup()
  const page = await open()
  fireEvent.click(page.getByRole('checkbox', { name: '档案项目 #1' }))
  controls.result = sheets.map(sheet => ({ ...sheet, count: 1, rows: [['不完整的内容']] }))
  click('生成预览')
  expect((await page.findByRole('alert')).textContent).toMatch(/无法核实预览/)
  expect(page.queryByText('不完整的内容')).toBeNull()
  expect(page.queryByRole('button', { name: '另存 XLSX' })).toBeNull()
  controls.previewError = 'REPORT_TOO_LARGE'
  click('生成预览')
  expect(await page.findByText(/台账范围过大/)).toBeTruthy()
  expect(page.queryByText('绝密错误哨兵')).toBeNull()
  expect(calls(save)).toHaveLength(0)
})
