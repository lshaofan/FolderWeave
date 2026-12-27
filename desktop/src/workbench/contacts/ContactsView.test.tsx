// @vitest-environment jsdom
import { act, cleanup, fireEvent, render, screen, waitFor, within } from '@testing-library/react'
import { afterEach, expect, it, vi } from 'vitest'
import type { invoke } from '@tauri-apps/api/core'
import { createDefaultHubState, type HubState } from '../../bridge/hub'
import { HubShell } from '../HubShell'

// 单独回应知识编辑器的窗口注册，保留通讯录实际发出的完整业务请求序列。
const send = vi.hoisted(() => vi.fn<typeof invoke>())
vi.mock('@tauri-apps/api/core', () => ({
  invoke: (cmd: string, args: Record<string, unknown>) =>
    cmd === 'hub_knowledge_editor' ? Promise.resolve() : send(cmd, args),
}))
afterEach(() => { cleanup(); send.mockReset() })

const shell = (id = 's', readOnly = false) => <HubShell host={{ version: '0.1.0', protocol: 1, capabilities: ['hub'] }}
  workspace={{ session: 'session-' + id, activeId: id, mode: readOnly ? 'readOnly' : 'organize', spaces: [{ id, name: id }] }}
  language="zh" restoreFocus={false}
  themePrefs={{ activeTheme: 'su_bai', followSystem: false, density: 'comfortable', highContrast: false,
    reducedMotion: false, installedThemeName: null }}
  onThemeChange={vi.fn()} onWorkspaceChange={vi.fn()} onToggleLanguage={vi.fn()}
  onExpired={vi.fn()} onOpenFolderPage={vi.fn()} onOpenLegacySuite={vi.fn()} onOpenSpaceFile={vi.fn()} />

function setup() {
  const state: HubState = { ...createDefaultHubState('s'), revision: 4, contacts: [
    { id: 'c1', name: '李明', org: '甲方', title: '经理', tags: ['跟进'], group: '客户' },
    { id: 'c2', name: '李明', org: '乙方', tags: ['交付'], group: '供应商' },
  ], contactAssignments: [] }
  for (const id of ['p1', 'p2']) state.projects.push({
    id, name: id === 'p1' ? '项目甲' : '项目乙', notes: '', department: '', code: '', projectType: '', stageId: 'stage-plan',
    progress: 0, manualProgress: false, startDate: null, dueDate: null, members: [], inboxItems: [],
    pinned: false, lastOpenedAt: 0, updatedAt: 0, createdAt: 0,
    folders: [{ id: 'f', name: '授权目录', kind: 'linked', linkedAt: 1, displayPath: '/private', status: 'available' }],
  })
  const detail = { ...state.contacts[0]!, workspaceId: 's', phone: '12345678', wechat: 'test', email: 'a@example.test',
    customFields: { 城市: '上海' }, reviews: [{ id: 'r', projectId: 'p1', idUnique: true, title: '真实评审', role: '主持人', stage: '已审' }] }
  send.mockImplementation(async (cmd, args) => {
    if (cmd === 'hub_contact_read') return detail
    if (cmd === 'hub_folder_page') throw 'Command hub_folder_page not found'
    if (cmd === 'hub_project_folder_entries') return { folderId: 'f', relPath: [], totalCount: 1, truncated: false,
      entries: [{ name: '合同.txt', relPath: ['合同.txt'], kind: 'file', ext: 'txt', sizeBytes: 10, childCount: null, modifiedAt: null }] }
    if (cmd === 'hub_target_resolve') return { spaceId: 's', projectId: 'p1', folderId: 'f', revision: state.revision,
      stableId: 'file-1', kind: 'file', relPath: ['合同.txt'], catalogRevision: 'v1' }
    if (cmd === 'hub_state_read' && (args as { session: string }).session === 'session-t') return createDefaultHubState('t')
    return state
  })
  return { state, detail }
}
const click = (name: string) => fireEvent.click(screen.getByRole('button', { name }))
const edit = (label: string, value: string) => fireEvent.change(screen.getByLabelText(label), { target: { value } })
const enter = async () => { await screen.findByTitle('项目甲'); click('通讯录') }

it('同名按单位区分，分组和标签可筛选，点选才读详情，编辑完整保留私有字段', async () => {
  setup()
  render(shell())
  await enter()
  expect(screen.getAllByText('李明')).toHaveLength(2)
  edit('筛选分组', '客户')
  expect(screen.getAllByText('李明')).toHaveLength(1)
  edit('筛选分组', '')
  edit('筛选标签', '跟进')
  expect(send.mock.calls.map(([name]) => name)).toEqual(['hub_state_read'])
  click('李明 · 甲方')
  await screen.findByText('真实评审')
  expect(document.body.innerHTML).not.toContain('12345678')
  click('查看联系方式')
  expect(screen.getByText('12345678')).toBeTruthy()
  click('编辑联系人')
  edit('电话', '87654321')
  await act(async () => { click('保存联系人') })
  expect(send.mock.calls.find(([cmd]) => cmd === 'hub_contact_upsert')?.[1]).toMatchObject({
    session: 'session-s', version: 1, guard: { expectedRevision: 4, spaceId: 's', operationId: expect.any(String) },
    input: { id: 'c1', name: '李明', org: '甲方', title: '经理', group: '客户', tags: ['跟进'],
      phone: '87654321', email: 'a@example.test', wechat: 'test', customFields: { 城市: '上海' } },
  })
})

it('同人在两个项目可有不同角色，改指派与解除指派不改联系人，评审任务不冒充历史', async () => {
  const { state } = setup()
  state.contactAssignments.push(
    { id: 'a1', contactId: 'c1', projectId: 'p1', role: '评审', kind: 'project' },
    { id: 'a2', contactId: 'c1', projectId: 'p2', role: '委托人', kind: 'project' },
    { id: 'a3', contactId: 'c1', projectId: 'p1', role: '复核', kind: 'review', reviewTitle: '计划评审' })
  render(shell())
  fireEvent.click(await screen.findByTitle('项目甲'))
  click('从通讯录指派')
  edit('选择联系人', 'c1')
  expect((screen.getByLabelText('选择项目') as HTMLSelectElement).value).toBe('p1')
  edit('角色', '经办')
  await act(async () => { click('保存指派') })
  expect(send.mock.calls.find(([cmd]) => cmd === 'hub_contact_assign')?.[1]).toMatchObject({
    input: { kind: 'project', projectId: 'p1', contactId: 'c1', role: '经办' },
    guard: { expectedRevision: 4, spaceId: 's' },
  })
  const links = await screen.findByRole('region', { name: '本地指派' })
  for (const text of ['评审', '委托人', '计划评审']) expect(within(links).getByText(text)).toBeTruthy()
  expect(within(links).queryByText('真实评审')).toBeNull()
  click('编辑指派 项目甲 · 评审')
  edit('角色', '负责人')
  await act(async () => { click('保存指派') })
  expect(send.mock.calls.filter(([cmd]) => cmd === 'hub_contact_assign').at(-1)?.[1]).toMatchObject({
    input: { id: 'a1', kind: 'project', projectId: 'p1', role: '负责人' },
  })
  click('移除指派 项目乙 · 委托人')
  await act(async () => { click('确认移除') })
  expect(send.mock.calls.find(([cmd]) => cmd === 'hub_contact_unassign')?.[1]).toMatchObject({ assignmentId: 'a2' })
  expect(send.mock.calls.some(([cmd]) => cmd === 'hub_contact_delete')).toBe(false)
})

it('从文件右键指派稳定原件，按身份反查，撤权立即清除文件名并丢弃晚到结果', async () => {
  const { state } = setup()
  const target = { kind: 'file' as const, spaceId: 's', projectId: 'p1', folderId: 'f', stableId: 'file-1' }
  state.contactAssignments.push({ id: 'a1', contactId: 'c1', projectId: 'p1', role: '起草人', kind: 'file', target })
  render(shell())
  fireEvent.click(await screen.findByTitle('项目甲'))
  fireEvent.contextMenu(await screen.findByTitle('合同.txt'))
  fireEvent.click(screen.getByRole('menuitem', { name: '指派联系人' }))
  await screen.findByText('授权目录 / 合同.txt')
  edit('选择联系人', 'c1')
  edit('角色', '经办')
  await act(async () => { click('保存指派') })
  const assignment = send.mock.calls.find(([cmd]) => cmd === 'hub_contact_assign')?.[1]
  expect(assignment).toMatchObject({ input: { kind: 'file', target: { ...target, catalogRevision: 'v1' } } })
  expect(JSON.stringify(assignment)).not.toContain('合同.txt')
  await screen.findByText('授权目录 / 合同.txt')
  expect(send.mock.calls.filter(([cmd]) => cmd === 'hub_target_resolve').at(-1)?.[1]).toMatchObject({
    query: { selector: { by: 'record', stableId: 'file-1' } },
  })
  const updated = structuredClone(state)
  updated.revision++
  updated.projects[0]!.folders = []
  send.mockResolvedValueOnce(updated)
  await act(async () => { window.dispatchEvent(new Event('folderweave-hub-roots-changed')) })
  expect(document.body.innerHTML).not.toContain('合同.txt')
  expect(screen.getByText('文件暂不可用')).toBeTruthy()
})

it.each(['csv', 'vcard'] as const)('%s 先预览重复，确认才原文提交，导出默认脱敏', async format => {
  const { state } = setup()
  const original = send.getMockImplementation()!
  send.mockImplementation(async (cmd, args) => {
    if (cmd === 'hub_contacts_import_preview') return { previewId: 'proof', added: 1, duplicates: 1, rows: [
      { name: '李明', org: '甲方', tags: [], duplicate: true }, { name: '李明', org: '丙方', tags: [], duplicate: false },
    ] }
    if (cmd === 'hub_contacts_export_preview') return { previewId: 'receipt', count: 2, text: '李明,甲方\r\n李明,乙方' }
    if (cmd === 'hub_contacts_export') return { count: 2, bytesWritten: 144 }
    return original(cmd, args)
  })
  render(shell())
  await enter()
  click('导入联系人')
  const text = format === 'csv' ? '\ufeffname,org,phone\r\n李明,甲方,12345678\r\n李明,丙方,5678\r\n'
    : 'BEGIN:VCARD\nVERSION:3.0\nFN:李明\nORG:甲方\nTEL:12345678\nEND:VCARD\nBEGIN:VCARD\nVERSION:3.0\nFN:李明\nORG:丙方\nEND:VCARD'
  const file = new File([text], format === 'csv' ? '本地.csv' : '本地.vcf')
  fireEvent.change(screen.getByLabelText('选择通讯录文件'), { target: { files: [file] } })
  expect(await screen.findByText('重复跳过')).toBeTruthy()
  expect(document.body.innerHTML).not.toContain('12345678')
  expect(send.mock.calls.at(-1)?.[1]).toMatchObject({ query: { spaceId: 's', expectedRevision: 4, format, text } })
  expect(send.mock.calls.some(([cmd]) => cmd === 'hub_contacts_import')).toBe(false)
  await act(async () => { click('确认导入 1 人') })
  expect(send.mock.calls.at(-1)).toEqual(['hub_contacts_import', expect.objectContaining({
    input: { format, text, previewId: 'proof' }, guard: { expectedRevision: 4, operationId: expect.any(String), spaceId: 's' },
  })])
  click('导出联系人')
  edit('导出格式', format)
  expect(screen.queryByText('另存到本机')).toBeNull()
  expect(send.mock.calls.some(([cmd]) => cmd === 'hub_contacts_export_preview')).toBe(false)
  await act(async () => { click('预览导出') })
  expect(send.mock.calls.at(-1)).toEqual(['hub_contacts_export_preview', {
    session: 'session-s', version: 1, query: { spaceId: 's', expectedRevision: state.revision, format, includePrivate: false },
  }])
  expect(screen.getByLabelText('导出内容').textContent).toBe('李明,甲方\r\n李明,乙方')
  expect(screen.getByText(/仍可能含/)).toBeTruthy()
  await act(async () => { click('另存到本机') })
  expect(send.mock.calls.at(-1)).toEqual(['hub_contacts_export', {
    session: 'session-s', version: 1, query: { spaceId: 's', expectedRevision: state.revision, format, includePrivate: false, previewId: 'receipt' },
  }])
})

it('选择文件后展示预览对应的文件名，取消选择保留二者，可重新选择同一文件', async () => {
  setup()
  render(shell())
  await enter()
  click('导入联系人')
  const input = screen.getByLabelText('选择通讯录文件')
  const file = new File(['name\n小明'], '报价人员.csv')
  const select = (files: File[]) => fireEvent.change(input, { target: { files } })
  for (const name of ['小明', '小李']) {
    send.mockResolvedValueOnce({ previewId: 'p', added: 1, duplicates: 0, rows: [{ name, tags: [], duplicate: false }] })
    select([file])
    await screen.findByText(name)
    expect(screen.getByText(file.name)).toBeTruthy()
    select([])
    expect(screen.getByText(file.name)).toBeTruthy()
    expect(screen.getByText(name)).toBeTruthy()
  }
  select([new File([new Uint8Array([255])], '编码错误.csv')])
  await screen.findByText('预览失败，请检查格式、编码和人数。')
  expect(screen.queryByText(file.name)).toBeNull()
  expect(screen.queryByText('小李')).toBeNull()
  expect(screen.queryByText('确认导入 1 人')).toBeNull()
  expect(send.mock.calls.filter(([cmd]) => cmd === 'hub_contacts_import_preview')).toHaveLength(2)
})

it('重复联系人、仍被引用的联系人分别保留草稿或详情，删除传入原修订和联系人身份', async () => {
  setup()
  render(shell())
  await enter()
  click('新建联系人')
  edit('姓名', '李明')
  edit('单位', '甲方')
  click('添加属性')
  edit('属性名 1', '别名')
  edit('属性值 1', '小明')
  send.mockRejectedValueOnce({ code: 'DUPLICATE_CONTACT' })
  await act(async () => { click('保存联系人') })
  expect(screen.getByDisplayValue('小明')).toBeTruthy()
  expect(screen.getByText('此单位已存在同名联系人。')).toBeTruthy()
  click('取消')
  click('李明 · 甲方')
  await screen.findByText('真实评审')
  click('删除联系人')
  send.mockRejectedValueOnce({ code: 'CONTACT_IN_USE' })
  await act(async () => { click('确认删除') })
  expect(screen.getByText('此联系人仍有指派或评审记录，无法删除。')).toBeTruthy()
  expect(screen.getByText('真实评审')).toBeTruthy()
  expect(send.mock.calls.at(-1)).toEqual(['hub_contact_delete', expect.objectContaining({
    contactId: 'c1', guard: { expectedRevision: 4, spaceId: 's', operationId: expect.any(String) },
  })])
})

it('授权刷新保留联系方式草稿，仍以编辑时修订提交，过期不关闭编辑页', async () => {
  const { state } = setup()
  render(shell())
  await enter()
  click('李明 · 甲方')
  await screen.findByText('真实评审')
  click('编辑联系人')
  edit('邮箱', 'private@example.test')
  send.mockResolvedValueOnce({ ...state, revision: 5 })
  await act(async () => { window.dispatchEvent(new Event('folderweave-hub-roots-changed')) })
  send.mockRejectedValueOnce({ code: 'STALE_REVISION' })
  await act(async () => { click('保存联系人') })
  expect(send.mock.calls.at(-1)?.[1]).toMatchObject({ guard: { expectedRevision: 4 }, input: { email: 'private@example.test' } })
  expect(screen.getByDisplayValue('private@example.test')).toBeTruthy()
})

it('只读不提供修改或导入导出，切空间后丢弃旧私有详情', async () => {
  const { detail } = setup()
  const ui = render(shell('s', true))
  await enter()
  let finish!: (reply: unknown) => void
  send.mockReturnValueOnce(new Promise(resolve => { finish = resolve }))
  click('李明 · 甲方')
  expect(screen.getByText('读取中…')).toBeTruthy()
  for (const name of ['新建联系人', '导入联系人', '导出联系人']) expect(screen.queryByText(name)).toBeNull()
  ui.rerender(shell('t'))
  await waitFor(() => expect(send.mock.calls.at(-1)?.[1]).toMatchObject({ session: 'session-t' }))
  await act(async () => { finish(detail) })
  click('通讯录')
  expect(screen.getByText('暂无联系人')).toBeTruthy()
  expect(document.body.innerHTML).not.toMatch(/12345678|真实评审|李明/)
})

it('手工核实文件后重复点击不会清除核实结果，改变路径必须重新核实', async () => {
  setup()
  render(shell())
  await enter()
  click('李明 · 甲方')
  await screen.findByText('真实评审')
  click('添加指派')
  edit('选择项目', 'p1')
  edit('指派类型', 'file')
  edit('角色', '经办')
  edit('文件相对路径', '合同.txt')
  click('核实文件')
  await screen.findByText('授权目录 / 合同.txt')
  click('核实文件')
  const submit = screen.getByRole('button', { name: '保存指派' }) as HTMLButtonElement
  expect(submit.disabled).toBe(false)
  edit('文件相对路径', '新合同.txt')
  expect(screen.queryByText('授权目录 / 合同.txt')).toBeNull()
  expect(submit.disabled).toBe(true)
})

it('私密导出预览只按需获取，切换格式、范围、授权修订后清除，另存失败提醒残留', async () => {
  const { state } = setup()
  render(shell())
  await enter()
  click('导出联系人')
  const include = () => fireEvent.click(screen.getByLabelText(/另含电话/))
  const preview = async () => {
    send.mockResolvedValueOnce({ previewId: 'private', count: 2, text: '李明 12345678' })
    await act(async () => { click('预览导出') })
    expect(screen.getByText('李明 12345678')).toBeTruthy()
  }
  const hidden = () => {
    expect(document.body.innerHTML).not.toContain('12345678')
    expect(screen.queryByText('另存到本机')).toBeNull()
  }
  include()
  hidden()
  await preview()
  include()
  hidden()
  include()
  await preview()
  edit('导出格式', 'vcard')
  hidden()
  if (!(screen.getByLabelText(/另含电话/) as HTMLInputElement).checked) include()
  await preview()
  send.mockResolvedValueOnce({ ...state, revision: 5 })
  await act(async () => { window.dispatchEvent(new Event('folderweave-hub-roots-changed')) })
  hidden()
  expect((screen.getByLabelText(/另含电话/) as HTMLInputElement).checked).toBe(false)
  include()
  await preview()
  send.mockRejectedValueOnce({ code: 'CONTACT_EXPORT_INCOMPLETE', message: '/private/secrets' })
  await act(async () => { click('另存到本机') })
  hidden()
  expect(screen.getByText(/可能残留/)).toBeTruthy()
  expect(document.body.innerHTML).not.toContain('/private/secrets')
})

it('按项目关联已有评审，只提交评审身份，反查不重复展示，失联不冒充真实评审', async () => {
  const { state } = setup()
  const original = send.getMockImplementation()!
  send.mockImplementation(async (cmd, args) => {
    if (cmd === 'hub_contact_reviews') return [{ id: 'r', projectId: 'p1', title: '真实评审', stage: '已审' }]
    if (cmd === 'hub_contact_assign') return { ...state, revision: 5, contactAssignments: [
      { id: 'a', contactId: 'c1', projectId: 'p1', role: '会签', kind: 'review', reviewId: 'r' },
      { id: 'b', contactId: 'c1', projectId: 'p2', role: '复核', kind: 'review', reviewId: 'gone' },
    ] }
    return original(cmd, args)
  })
  render(shell())
  await enter()
  click('李明 · 甲方')
  await screen.findByText('真实评审')
  click('添加指派')
  edit('选择项目', 'p1')
  edit('指派类型', 'record')
  await screen.findByRole('option', { name: '真实评审 · 已审' })
  expect(send.mock.calls.at(-1)).toEqual(['hub_contact_reviews', {
    version: 1, session: 'session-s', query: { spaceId: 's', expectedRevision: 4, projectId: 'p1' },
  }])
  edit('已有评审', 'r')
  edit('角色', '会签')
  await act(async () => { click('保存指派') })
  expect(send.mock.calls.find(([cmd]) => cmd === 'hub_contact_assign')?.[1]).toEqual(expect.objectContaining({
    input: { kind: 'review', reviewId: 'r', projectId: 'p1', contactId: 'c1', role: '会签' },
  }))
  expect(screen.getAllByText('真实评审')).toHaveLength(1)
  expect(within(screen.getByText('真实评审').closest('.contact-assignment') as HTMLElement)
    .getByRole('button', { name: '解除关联 项目甲 · 会签' })).toBeTruthy()
  expect(screen.getByText('评审暂不可用')).toBeTruthy()
  expect(within(screen.getByRole('region', { name: '本地指派' })).queryByText('会签')).toBeNull()
  click('解除关联 项目甲 · 会签')
  await act(async () => { click('确认移除') })
  expect(send.mock.calls.find(([cmd]) => cmd === 'hub_contact_unassign')?.[1]).toMatchObject({ assignmentId: 'a' })
})

it('切项目后清除已选评审并丢弃迟到候选，拒绝跨项目回复', async () => {
  setup()
  render(shell())
  await enter()
  click('李明 · 甲方')
  await screen.findByText('真实评审')
  click('添加指派')
  edit('选择项目', 'p1')
  edit('角色', '会签')
  const candidate = { id: 'r', projectId: 'p1', title: '旧项目评审', stage: '已审' }
  send.mockResolvedValueOnce([candidate])
  edit('指派类型', 'record')
  await screen.findByRole('option', { name: '旧项目评审 · 已审' })
  edit('已有评审', 'r')
  const save = screen.getByRole('button', { name: '保存指派' }) as HTMLButtonElement
  expect(save.disabled).toBe(false)
  let complete!: (value: unknown) => void
  send.mockReturnValueOnce(new Promise(resolve => { complete = resolve }))
  edit('选择项目', 'p2')
  expect(save.disabled).toBe(true)
  expect(document.body.innerHTML).not.toContain('旧项目评审')
  send.mockResolvedValueOnce([])
  edit('选择项目', 'p1')
  await screen.findByText('此项目暂无评审')
  await act(async () => { complete([{ ...candidate, projectId: 'p2', title: '迟到回复' }]) })
  expect(document.body.innerHTML).not.toContain('迟到回复')
  send.mockResolvedValueOnce([candidate])
  edit('选择项目', 'p2')
  await screen.findByText('无法读取评审')
  expect(document.body.innerHTML).not.toContain('旧项目评审')
  expect(save.disabled).toBe(true)
})

it.each([1, 2])('同号评审显示 %i 条本人真实参与记录，旧指派单列、只能对指派解绑', async count => {
  const { state, detail } = setup()
  const row = { ...detail.reviews[0]!, idUnique: false }
  detail.reviews = [row, { ...row, title: '另一场评审', role: '意见负责人' }].slice(0, count)
  detail.reviews.push({ ...row, projectId: 'p2', title: '其他项目同号', idUnique: true })
  state.contactAssignments.push(
    { id: 'pending', contactId: 'c1', projectId: 'p1', role: '会签', kind: 'review', reviewId: 'r' },
    { id: 'other', contactId: 'c1', projectId: 'p2', role: '经办', kind: 'review', reviewId: 'r' },
  )
  render(shell())
  await enter()
  click('李明 · 甲方')
  await screen.findByText('真实评审')
  const reviewRow = (title: string) => within(screen.getByText(title).closest('.contact-assignment') as HTMLElement)
  expect(reviewRow('真实评审').getByText('已审 · 主持人')).toBeTruthy()
  expect(reviewRow('真实评审').queryByText('解除关联')).toBeNull()
  if (count === 2) {
    expect(reviewRow('另一场评审').getByText('已审 · 意见负责人')).toBeTruthy()
    expect(reviewRow('另一场评审').queryByText('解除关联')).toBeNull()
  }
  expect(reviewRow('其他项目同号').getByRole('button', { name: '解除关联 项目乙 · 经办' })).toBeTruthy()
  fireEvent.click(reviewRow('评审暂不可用').getByRole('button', { name: '解除关联 项目甲 · 会签' }))
  await act(async () => { click('确认移除') })
  expect(send.mock.calls.find(([cmd]) => cmd === 'hub_contact_unassign')?.[1]).toMatchObject({ assignmentId: 'pending' })
})

it('旧回复未明确说明评审编号唯一，不按可见条数推断', async () => {
  const { state, detail } = setup()
  state.contactAssignments.push({ id: 'a', contactId: 'c1', projectId: 'p1', role: '会签', kind: 'review', reviewId: 'r' })
  render(shell())
  await enter()
  send.mockResolvedValueOnce({ ...detail, reviews: [{ ...detail.reviews[0], idUnique: undefined }] })
  click('李明 · 甲方')
  await screen.findByText('真实评审')
  expect(screen.getByText('评审暂不可用')).toBeTruthy()
  expect(screen.getByRole('button', { name: '解除关联 项目甲 · 会签' })).toBeTruthy()
})

it('只负责项目时按联系人编号反查并回跳，不按旧角色名称匹配同名联系人', async () => {
  const { state, detail } = setup()
  detail.reviews = []
  state.projects[0]!.ownerContactId = 'c2'
  state.projects[0]!.members = [{id:'m1', name:'李明', role:'owner', note:''}]
  state.projects[1]!.ownerContactId = 'c1'
  render(shell())
  await enter()
  click('李明 · 甲方')
  const owned = await screen.findByRole('region', {name:'负责项目'})
  expect(within(owned).queryByText('项目甲')).toBeNull()
  expect(screen.queryByText('暂无指派')).toBeNull()
  expect(screen.getByRole('button',{name:'删除联系人'}).hasAttribute('disabled')).toBe(true)
  expect(within(owned).queryByRole('button',{name:/移除指派/})).toBeNull()
  fireEvent.click(within(owned).getByRole('button',{name:'项目乙'}))
  await screen.findByTitle('详情表单')
  expect(send.mock.calls.find(([cmd]) => cmd === 'hub_project_touch')?.[1]).toMatchObject({projectId:'p2'})
  expect(send.mock.calls.some(([cmd]) => cmd === 'hub_contact_delete')).toBe(false)
})

it('同一项目的负责人和独立指派分别可辨，只有独立指派可移除', async () => {
  const { state } = setup()
  state.projects[0]!.ownerContactId = 'c1'
  state.contactAssignments.push({id:'a1',contactId:'c1',projectId:'p1',role:'负责人',kind:'project'})
  render(shell())
  await enter()
  click('李明 · 甲方')
  const owned = await screen.findByRole('region',{name:'负责项目'})
  const local = screen.getByRole('region',{name:'本地指派'})
  expect(within(owned).getAllByText('项目甲')).toHaveLength(1)
  expect(within(local).getAllByText('项目甲')).toHaveLength(1)
  expect(screen.getAllByRole('button',{name:/移除指派/})).toHaveLength(1)
  expect(within(local).getByRole('button',{name:'移除指派 项目甲 · 负责人'})).toBeTruthy()
})

it('地区筛选按省市区和项目角色匹配，同名单位不借用别处的角色或联系人地点', async () => {
  const {state} = setup()
  const [a,b]=state.projects
  Object.assign(a!,{name:'同名工程',location:'甲省 / 青城市 / 东区'})
  Object.assign(b!,{name:'同名工程',location:'乙省 / 青城市 / 东区',stageId:'phase2'})
  state.prefs.stages.push({name:'阶段乙',id:'phase2',color:'#444444',defaultProgress:40})
  state.contacts[0]!.org=state.contacts[1]!.org='同名单位'
  state.contacts[0]!.tags=['地点：甲省 / 青城市 / 东区','供应商']
  state.contacts[1]!.tags=['地点：乙省 / 青城市 / 东区']
  state.contacts.push({id:'c3',name:'未填联系人',tags:['上海','客户']})
  state.contactAssignments.push(
    {kind:'project',id:'a',contactId:'c1',projectId:'p1',role:'业主'},
    {kind:'project',id:'b',contactId:'c2',projectId:'p2',role:'供应商'},
    {kind:'project',id:'c',contactId:'c1',projectId:'p2',role:'施工方'},
  )
  render(shell())
  await screen.findAllByTitle('同名工程')
  click('通讯录')
  click('按地区')
  const missing=within(screen.getByRole('region',{name:'未填地区'}))
  expect(missing.getByText('未填联系人')).toBeTruthy()
  expect(screen.getByText('甲省 / 青城市')).toBeTruthy()
  expect(screen.getByText('乙省 / 青城市')).toBeTruthy()
  const choose=(label:string,text:string)=>edit(label,(within(screen.getByLabelText(label)).getByText(text) as HTMLOptionElement).value)
  choose('城市','甲省 / 青城市')
  choose('区县','东区')
  choose('角色','项目指派 · 供应商')
  expect(screen.getByText('没有匹配的项目或联系人')).toBeTruthy()
  choose('城市','乙省 / 青城市')
  choose('阶段','阶段乙')
  expect(screen.queryByText('同名工程 #1')).toBeNull()
  expect(screen.getByText('同名工程 #2')).toBeTruthy()
  expect(screen.queryByText('李明 · 同名单位 #1')).toBeNull()
  expect(screen.getByText('李明 · 同名单位 #2')).toBeTruthy()
  expect(send.mock.calls.some(([cmd])=>cmd==='hub_contact_read')).toBe(false)
  fireEvent.click(screen.getByText('同名工程 #2'))
  await waitFor(()=>expect(send.mock.calls.find(([cmd])=>cmd==='hub_project_touch')?.[1]).toMatchObject({projectId:'p2'}))
  expect(document.querySelector('.hub-pcanvas-stage')).toBeTruthy()
})

it('公开地点标签由用户填写，私有城市、电话和其他标签保持原值，超长拒绝保存',async()=>{
 const {detail}=setup()
 detail.tags=['跟进','地点：上海市 / 浦东新区','自定义']
 render(shell())
 await enter()
 click('李明 · 甲方')
 await screen.findByText('真实评审')
 click('编辑联系人')
 expect((screen.getByLabelText('公开地点标签') as HTMLTextAreaElement).value).toBe('上海市 / 浦东新区')
 expect((screen.getByLabelText('标签') as HTMLTextAreaElement).value).toBe('跟进\n自定义')
 edit('公开地点标签','沪'.repeat(78))
 click('保存联系人')
 expect(screen.getByRole('alert').textContent).toContain('80')
 expect(send.mock.calls.some(([cmd])=>cmd==='hub_contact_upsert')).toBe(false)
 edit('公开地点标签','江苏省 / 苏州市 / 姑苏区\n北京市 / 朝阳区')
 await act(async()=>{click('保存联系人')})
 const result=send.mock.calls.find(([cmd])=>cmd==='hub_contact_upsert')?.[1]
 expect(result).toMatchObject({input:{id:'c1',phone:'12345678',customFields:{城市:'上海'},tags:['跟进','地点：江苏省 / 苏州市 / 姑苏区','自定义','地点：北京市 / 朝阳区']},guard:{expectedRevision:4}})
})
it('未填地区不读取私有城市，旧地点整段可查，联系人可按稳定 ID 进入详情',async()=>{
 const {state}=setup()
 state.projects[0]!.location='旧园区 / A座 / B层 / 东侧'
 state.projects[1]!.location='北京市 / 朝阳区'
 state.projects[1]!.ownerContactId='c1'
 state.contacts[0]!.tags=['地点：北京市 / 朝阳区']
 render(shell('s',true))
 await enter()
 click('按地区')
 expect(screen.queryByText('上海')).toBeNull()
 expect(screen.getByLabelText('城市').textContent).not.toContain('旧园区')
 expect(screen.getByLabelText('角色').textContent).toContain('负责人')
 edit('搜索项目、联系人或地点','B层 / 东侧')
 expect(screen.getByText('项目甲',{selector:'.place-result strong'})).toBeTruthy()
 click('清空筛选')
 edit('城市','北京市')
 edit('角色',(within(screen.getByLabelText('角色')).getByText('项目负责人') as HTMLOptionElement).value)
 fireEvent.click(screen.getByText('李明 · 甲方'))
 await screen.findByText('真实评审')
 expect(send.mock.calls.find(([cmd])=>cmd==='hub_contact_read')?.[1]).toMatchObject({query:{contactId:'c1'}})
 expect(screen.queryByText('12345678')).toBeNull()
})

it.each([
  { field: '标签', input: '跟进中\n自定义', expected: ['地点：苏州', '跟进中', '地点： 苏州', '自定义', '地点：地点：厂区'] },
  { field: '公开地点标签', input: '南京\n上海\n厂区', expected: ['地点：南京', '跟进', '地点：上海', '自定义', '地点：厂区'] },
  { field: '公开地点标签', input: '苏州\n 苏州\n地点：厂区\n南京', expected: ['地点：苏州', '跟进', '地点： 苏州', '自定义', '地点：地点：厂区', '地点：南京'] },
  { field: '职位', input: '项目经理', expected: ['地点：苏州', '跟进', '地点： 苏州', '自定义', '地点：地点：厂区'] },
])('地点旧档单改 $field 时保留未改栏的原串和次序，重新读取不再改写', async ({ field, input, expected }) => {
  const { detail } = setup()
  detail.tags = ['地点：苏州', '跟进', '地点： 苏州', '自定义', '地点：地点：厂区']
  const savedTags = () => {
    const args = send.mock.calls.filter(([cmd]) => cmd === 'hub_contact_upsert').at(-1)?.[1]
    return (args as { input: { tags: string[] } }).input.tags
  }
  for (const [label, value] of [[field, input], ['姓名', '李明甲']] as const) {
    const view = render(shell())
    await enter()
    click('李明 · 甲方')
    await screen.findByText('真实评审')
    click('编辑联系人')
    edit(label, value)
    await act(async () => { click('保存联系人') })
    expect(savedTags()).toEqual(expected)
    detail.tags = savedTags()
    view.unmount()
  }
  expect(send.mock.calls.filter(([cmd]) => cmd === 'hub_contact_upsert')).toHaveLength(2)
})

it('从筛选后的同名联系人进入真实评审，返回仍选中原联系人', async () => {
  const { detail } = setup()
  const previous = send.getMockImplementation()!
  send.mockImplementation((cmd, args) => cmd === 'hub_contact_reviews' ? Promise.resolve(detail.reviews) : previous(cmd, args))
  render(shell())
  await enter()
  edit('筛选分组', '客户')
  click('李明 · 甲方')
  fireEvent.click(await screen.findByRole('button', {name:'真实评审'}))
  expect(await screen.findByRole('heading', { name:'真实评审' })).toBeTruthy()
  click('返回通讯录')
  expect(await screen.findByRole('button', {name:'真实评审'})).toBeTruthy()
  expect(screen.getByDisplayValue('客户')).toBeTruthy()
  expect(screen.queryByRole('button', { name: '李明 · 乙方' })).toBeNull()
})
