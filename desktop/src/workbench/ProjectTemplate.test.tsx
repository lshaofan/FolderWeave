// @vitest-environment jsdom
import { act, cleanup, fireEvent, screen, waitFor, within } from '@testing-library/react'
import { afterEach, expect, it, vi } from 'vitest'
import type { HubState } from '../bridge/hub'
import { change, click, fixture, send } from './canvasFixture'

vi.mock('@tauri-apps/api/core', () => ({ invoke: vi.fn() }))

afterEach(() => {
  cleanup()
  send.mockReset()
})

const prepare = 'hub_project_template_prepare'
const preview = 'hub_project_template_preview'
const apply = 'hub_project_template_apply'
const save = 'hub_project_template_export'
const calls = (name: string) => send.mock.calls.filter(([cmd]) => cmd === name).map(([, args]) => args)

const plan = {
  directories: ['工作资料/交付'], stages: ['立项'],
  reviews: ['评审占位 1'], rules: ['规则占位 1'], fields: ['编号'],
  roles: ['项目负责人'], references: ['资料占位 1'],
}
const task = {
  id: 't1', title: '整理需求', kind: 'task', priority: 'normal', weight: 1, startOffset: 0,
  dueOffset: 2, dependencies: [], roleId: 'r1', milestone: false, subtasks: ['核对现场资料', '完成样本归档'],
}

function testHost() {
  const { mount } = fixture()
  const original = send.getMockImplementation()!
  let current: HubState | undefined
  const control = {
    rejectPrepare: '', rejectExport: '', waitForPreview: undefined as Promise<void> | undefined,
    ownerRole: 'r-owner', previewConflicts: [] as string[],
  }
  send.mockImplementation(async (cmd, args) => {
    if (cmd === 'hub_state_read' || cmd === 'hub_project_touch') {
      if (current) return current
      current = structuredClone(await original(cmd, args)) as HubState
      current.contacts = [
        { id: 'c1', name: '本地负责人', org: '甲方单位', tags: [] },
        { id: 'c2', name: '本地负责人', org: '乙方单位', tags: [] },
      ]
      current.libraryItems = [{
        id: 'l1', title: '本地资料', typeId: 'reference', subcategory: '', date: '', sourceOrg: '',
        region: '', code: '', validity: 'effective', tags: [], notes: '', storageMode: 'reference',
        attachedFileName: null, projectIds: [], createdAt: 1, updatedAt: 1,
      }]
      return current
    }
    if (cmd === prepare && control.rejectPrepare) throw { code: control.rejectPrepare, message: '/private/source' }
    if (cmd === prepare) return {
      templateId: 'template-id', name: '结构样板', version: 1, ...plan, canvasTitles: ['关系节点'],
      projectType: '专业评审', ownerRole: control.ownerRole, additionalTexts: ['附录字样'],
      roles: [{ id: 'r1', label: '项目负责人' }, { id: 'r-owner', label: '负责人' }], references: [{ id: 'ref1', label: '资料占位 1' }],
      tasks: [task, { ...task, id: 't2', title: '终审', startOffset: 2, subtasks: [], dependencies: ['t1'], milestone: true }],
      warnings: ['STRUCTURE_ONLY'],
    }
    if (cmd === preview) {
      await control.waitForPreview
      const { query } = args as { query: { name: string; startDate: string } }
      const due = query.startDate === '2028-02-27' ? '2028-02-29' : '2028-03-03'
      return {
        previewId: 'preview-' + calls(preview).length, startDate: query.startDate, dueDate: due,
        tasks: [
          { ...task, startDate: query.startDate, dueDate: due },
          { ...task, id: 't2', title: '终审', startDate: due, dueDate: due, subtasks: [], dependencies: ['t1'], milestone: true },
        ],
        conflicts: query.name === '档案项目' ? ['PROJECT_NAME_EXISTS'] : control.previewConflicts,
        warnings: [],
      }
    }
    if (cmd === apply && current) {
      current = { ...current, revision: 2, relatedProjectId: 'new', projects: [
        { ...current.projects[0]!, id: 'new', name: '按样板创建', folders: [], templatePlan: plan },
        ...current.projects,
      ] as HubState['projects'] }
      return current
    }
    if (cmd === save && control.rejectExport) throw { code: control.rejectExport, message: '/private/output' }
    if (cmd === save) return { saved: true, fileName: '结构样板.fwtemplate' }
    return original(cmd, args)
  })
  return { mount, control }
}

const button = (name: string) => screen.getByRole<HTMLButtonElement>('button', { name })

it('从新建项目选本地包，重新核对冲突和日期，生成后打开宿主返回的新项目', async () => {
  await testHost().mount()
  fireEvent.click(screen.getByLabelText('新建项目'))
  fireEvent.click(within(screen.getByRole('region', { name: /新建项目/ })).getByRole('button', { name: '从模板新建' }))
  fireEvent.change(await screen.findByLabelText('选择本地模板包'), {
    target: { files: [new File(['{"version":1}'], '结构.fwtemplate')] },
  })
  expect(await screen.findByText('关系节点')).toBeTruthy()
  expect(calls(prepare)).toEqual([{
    version: 1, session: 'session',
    query: { spaceId: 's', expectedRevision: 1, source: { kind: 'package', text: '{"version":1}' } },
  }])
  change('项目名称', '档案项目')
  change('开始日期', '2028-02-27')
  const choices = within(screen.getByLabelText('项目负责人'))
  expect(choices.getByRole('option', { name: '本地负责人 · 甲方单位' })).toBeTruthy()
  expect(choices.getByRole('option', { name: '本地负责人 · 乙方单位' })).toBeTruthy()
  change('项目负责人', 'c1')
  change('资料占位 1', 'l1')
  click('预览排期与冲突')
  expect(await screen.findByText('已经有同名项目。')).toBeTruthy()
  expect(document.activeElement).toBe(screen.getByRole('heading', { name: '排期预览' }))
  expect(button('生成项目').disabled).toBe(true)
  expect(calls(apply)).toHaveLength(0)
  change('项目名称', '按样板创建')
  click('预览排期与冲突')
  await waitFor(() => expect(button('生成项目').disabled).toBe(false))
  expect(screen.getAllByText(/2028-02-29/).length).toBeGreaterThan(0)
  expect(within(screen.getByRole('table')).getByText('终审').closest('tr')?.textContent).toContain('整理需求')
  change('开始日期', '2028-03-01')
  expect(button('生成项目').disabled).toBe(true)
  click('预览排期与冲突')
  expect(await screen.findAllByText(/2028-03-03/)).not.toHaveLength(0)
  const bindings = within(screen.getByRole('region', { name: '绑定预览' }))
  expect(bindings.getByText('本地资料')).toBeTruthy()
  expect(bindings.getByText('本地负责人 · 甲方单位')).toBeTruthy()
  expect(calls(preview)[2]).toMatchObject({ query: {
    startDate: '2028-03-01', roleMappings: { r1: 'c1' }, referenceMappings: { ref1: 'l1' },
  } })
  click('生成项目')
  expect(await screen.findByRole('heading', { name: '按样板创建' })).toBeTruthy()
  expect(calls(apply)[0]).toMatchObject({
    input: { previewId: 'preview-3' }, guard: { spaceId: 's', expectedRevision: 1, operationId: expect.any(String) },
  })
})

it('提取后先审阅结构与待用计划，取消另存保留本次预览且可重试', async () => {
  const { mount, control } = testHost()
  await mount()
  fireEvent.click(screen.getAllByRole('button', { name: '项目' })[0]!)
  click('项目模板')
  click('提取模板')
  change('模板名称', '提取样板')
  click('预览提取内容')
  expect(await screen.findByText('工作资料/交付')).toBeTruthy()
  expect(calls(prepare)[0]).toMatchObject({ query: {
    source: { kind: 'project', projectId: 'p', name: '提取样板' },
  } })
  expect(calls(save)).toHaveLength(0)
  control.rejectExport = 'CANCELLED'
  click('另存模板包')
  expect(await screen.findByText('已取消另存。')).toBeTruthy()
  expect(screen.getByText('工作资料/交付')).toBeTruthy()
  control.rejectExport = ''
  click('另存模板包')
  expect(await screen.findByText(/已另存.*结构样板.fwtemplate/)).toBeTruthy()
  expect(calls(save)[0]).toMatchObject({
    input: { templateId: 'template-id' }, guard: { spaceId: 's', expectedRevision: 1, operationId: expect.any(String) },
  })
  expect(calls(apply)).toHaveLength(0)

  click('使用此模板')
  change('项目名称', '按样板创建')
  change('开始日期', '2028-02-27')
  click('预览排期与冲突')
  await waitFor(() => expect(button('生成项目').disabled).toBe(false))
  click('生成项目')
  fireEvent.click(await screen.findByRole('button', { name: '模板计划' }))
  expect(screen.getByRole('heading', { name: '待用结构' })).toBeTruthy()
  expect(screen.getByText('规则占位 1')).toBeTruthy()
  expect(screen.getByText('评审占位 1')).toBeTruthy()
  expect(calls(apply)).toHaveLength(1)
  expect(calls('hub_project_create_folder')).toHaveLength(0)
})

it('拒绝未知版本，并在离开模板页后丢弃迟到的排期预览', async () => {
  const { mount, control } = testHost()
  await mount('readOnly')
  fireEvent.click(screen.getAllByRole('button', { name: '项目' })[0]!)
  click('项目模板')
  function choose(file: File) {
    fireEvent.change(screen.getByLabelText('选择本地模板包'), { target: { files: [file] } })
  }
  control.rejectPrepare = 'UNSUPPORTED_VERSION'
  choose(new File(['{"version":99}'], '未知版本.fwtemplate'))
  expect(await screen.findByText('模板包版本不兼容。')).toBeTruthy()
  expect(screen.queryByText('/private/source')).toBeNull()
  expect(screen.queryByRole('button', { name: '生成项目' })).toBeNull()
  control.rejectPrepare = ''
  choose(new File(['{"version":1}'], '版本一.fwtemplate'))
  expect(await screen.findByText('关系节点')).toBeTruthy()
  change('项目名称', '按样板创建')
  change('开始日期', '2028-02-27')
  click('预览排期与冲突')
  expect(await screen.findByRole('heading', { name: '排期预览' })).toBeTruthy()
  expect(button('生成项目').disabled).toBe(true)
  let release: () => void = () => {}
  control.waitForPreview = new Promise(resolve => { release = resolve })
  click('预览排期与冲突')
  click('返回')
  await act(async () => release())
  expect(screen.queryByRole('heading', { name: '排期预览' })).toBeNull()
  expect(calls(apply)).toHaveLength(0)
})

it('另存前展示全部保留文字，导入时按宿主的负责人角色预览实际指派', async () => {
  const { mount, control } = testHost()
  await mount()
  fireEvent.click(screen.getAllByRole('button', { name: '项目' })[0]!)
  click('项目模板')
  click('提取模板')
  change('模板名称', '提取样板')
  click('预览提取内容')
  expect(await screen.findByText('专业评审')).toBeTruthy()
  for (const text of ['核对现场资料', '完成样本归档', '附录字样']) {
    expect(screen.getByText(text)).toBeTruthy()
  }
  expect(screen.getByText(/自动筛查可能漏掉敏感信息/)).toBeTruthy()
  expect(calls(save)).toHaveLength(0)
  click('另存模板包')
  expect(await screen.findByText(/已另存.*结构样板.fwtemplate/)).toBeTruthy()
  click('使用模板')
  fireEvent.change(screen.getByLabelText('选择本地模板包'), {
    target: { files: [new File(['{"version":1}'], '结构样板.fwtemplate')] },
  })
  expect(await screen.findByText('专业评审')).toBeTruthy()
  for (const text of ['核对现场资料', '完成样本归档', '附录字样']) {
    expect(screen.getByText(text)).toBeTruthy()
  }
  change('项目名称', '按样板创建')
  change('开始日期', '2028-02-27')
  change('项目负责人', 'c1')
  const ownerGroup = within(screen.getByRole('group', { name: '项目负责人指派' }))
  fireEvent.change(ownerGroup.getByLabelText('负责人联系人'), { target: { value: 'c2' } })
  control.previewConflicts = ['DUPLICATE_ASSIGNMENT']
  click('预览排期与冲突')
  const owner = await screen.findByText('实际项目负责人')
  expect(owner.nextElementSibling?.textContent).toBe('本地负责人 · 乙方单位')
  expect(screen.getByRole('alert').textContent).toContain('同一联系人重复匹配了同名角色')
  expect(button('生成项目').disabled).toBe(true)
  expect(calls(preview)[0]).toMatchObject({ query: { roleMappings: { r1: 'c1', 'r-owner': 'c2' } } })
  expect(calls(apply)).toHaveLength(0)
})

it('负责人槽与回执不一致时拦截模板，无法另存或使用', async () => {
  const { mount, control } = testHost()
  control.ownerRole = 'unknown-role'
  await mount()
  fireEvent.click(screen.getAllByRole('button', { name: '项目' })[0]!)
  click('项目模板')
  click('提取模板')
  change('模板名称', '提取样板')
  click('预览提取内容')
  expect(await screen.findByText('模板回执不完整或已变化，请重新预览。')).toBeTruthy()
  expect(screen.queryByRole('button', { name: '另存模板包' })).toBeNull()
  expect(screen.queryByRole('button', { name: '使用此模板' })).toBeNull()
  expect(calls(save)).toHaveLength(0)
})

it('切到模板再返回保留原草稿和焦点，取消不生成项目', async () => {
  await testHost().mount()
  fireEvent.click(screen.getByLabelText('新建项目'))
  fireEvent.change(screen.getByPlaceholderText('项目名称'), { target: { value: '保留草稿' } })
  click('从模板新建')
  click('返回')
  expect(await screen.findByDisplayValue('保留草稿')).toBeTruthy()
  expect(document.activeElement).toBe(button('从模板新建'))
  click('取消')
  expect(calls(apply)).toHaveLength(0)
  expect(calls('hub_project_create')).toHaveLength(0)
})
