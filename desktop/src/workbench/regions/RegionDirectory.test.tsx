// @vitest-environment jsdom
import { cleanup, fireEvent, render, screen, within } from '@testing-library/react'
import { afterEach, expect, it, vi } from 'vitest'
import { createDefaultHubState, type HubProject } from '../../bridge/hub'
import { RegionDirectory } from './RegionDirectory'

afterEach(cleanup)
function setup() {
  const state = createDefaultHubState('s')
  const props = { state, zh: true, openContact: vi.fn(), openProject: vi.fn(), back: vi.fn() }
  state.contacts = ['甲', '乙', '丙'].map((name, i) => ({ id: 'c' + i, name, tags: ['地点：北京市 / 西城区'] }))
  state.projects = ['工程A', '工程B', '工程C'].map(
    (name, i) => ({ id: 'p' + i, name, stageId: 'stage-plan', location: '北京市 / 西城区' }) as HubProject,
  )
  return props
}
function pick(label: string, title: string) {
  const field = screen.getByLabelText(label)
  const option = within(field).getByRole<HTMLOptionElement>('option', { name: title })
  fireEvent.change(field, { target: { value: option.value } })
}
const results = () => Array.from(document.querySelectorAll('.place-result strong'), (node) => node.textContent)
it('两个失效阶段合用一个筛选项，不与用户自建未归类阶段混淆', () => {
  const props = setup()
  const { state } = props
  state.prefs.stages.push({ id: 'custom', name: '未归类阶段', color: '#000000', defaultProgress: 0 })
  state.projects.forEach((p, i) => {
    p.stageId = ['s1', 's2', 'custom'][i]!
    p.ownerContactId = 'c' + i
  })
  render(<RegionDirectory {...props} />)
  const options = Array.from(screen.getByLabelText('阶段').querySelectorAll('option'), (o) => o.textContent)
  expect(new Set(options).size).toBe(options.length)
  pick('阶段', '未归类阶段（原阶段不可用）')
  expect(results()).toEqual(['工程A', '工程B', '甲', '乙'])
  pick('阶段', '未归类阶段')
  expect(results()).toEqual(['工程C', '丙'])
})
it('同名项目负责人、项目、文件与评审指派按来源独立，切换语言不改变选择', () => {
  const props = setup()
  const { state } = props
  state.projects[0]!.ownerContactId = 'c0'
  state.contactAssignments = [
    { id: 'a0', kind: 'file', role: '负责人', projectId: 'p0', contactId: 'c0' },
    { id: 'a1', kind: 'project', role: '负责人', projectId: 'p0', contactId: 'c1' },
    { id: 'a2', kind: 'file', role: '负责人', projectId: 'p1', contactId: 'c1' },
    { id: 'a3', kind: 'review', reviewTitle: '内部计划', role: '负责人', projectId: 'p1', contactId: 'c2' },
    { id: 'a4', kind: 'project', role: '供应商', projectId: 'p2', contactId: 'c2' },
  ]
  const view = render(<RegionDirectory {...props} />)
  pick('角色', '项目负责人')
  expect(results()).toEqual(['工程A', '甲'])
  expect(screen.getByRole('button', { name: '项目负责人 · 甲' })).toBeTruthy()
  view.rerender(<RegionDirectory {...props} zh={false} />)
  expect(results()).toEqual(['工程A', '甲'])
  expect(screen.getByRole('button', { name: 'Project owner · 甲' })).toBeTruthy()
  view.rerender(<RegionDirectory {...props} />)
  pick('角色', '项目指派 · 负责人')
  expect(results()).toEqual(['工程A', '乙'])
  pick('角色', '文件指派 · 负责人')
  expect(results()).toEqual(['工程A', '工程B', '甲', '乙'])
  expect(screen.getByRole('button', { name: '文件指派 · 负责人 · 甲' })).toBeTruthy()
  pick('角色', '本地评审计划 · 负责人')
  expect(results()).toEqual(['工程B', '丙'])
  pick('角色', '项目指派 · 供应商')
  expect(results()).toEqual(['工程C', '丙'])
})

it('评审计划和已有评审关联同人同角色可分别筛选，均不显示私有评审信息', () => {
  const props = setup()
  const common = { kind: 'review' as const, projectId: 'p0', contactId: 'c0', role: '校核' }
  props.state.contactAssignments = [
    { ...common, id: 'a0', reviewTitle: '私密计划标题' },
    { ...common, id: 'a1', reviewId: 'private-review-id' },
  ]
  const view = render(<RegionDirectory {...props} />)
  expect(document.body.innerHTML).not.toMatch(/私密计划标题|private-review-id/)
  for (const title of ['本地评审计划', '已有评审关联']) {
    pick('角色', title + ' · 校核')
    expect(results()).toEqual(['工程A', '甲'])
    expect(screen.getAllByRole('button', { name: /校核 · 甲$/ })).toHaveLength(1)
    expect(screen.getByRole('button', { name: title + ' · 校核 · 甲' })).toBeTruthy()
  }
  view.rerender(<RegionDirectory {...props} zh={false} />)
  expect(screen.getByRole('button', { name: 'Linked review · 校核 · 甲' })).toBeTruthy()
  expect(screen.getByRole('option', { name: 'Local review plan · 校核' })).toBeTruthy()
})
