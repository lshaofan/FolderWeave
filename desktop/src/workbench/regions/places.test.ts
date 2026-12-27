import { expect, it } from 'vitest'
import { createDefaultHubState, type HubProject } from '../../bridge/hub'
import { emptyFilters, filterPlaces, parsePlace, placeIndex } from './places'
it('地点标签支持省市、直辖市及清晰的省市区分隔，旧地点原文不变', () => {
  expect(parsePlace('北京市')).toEqual({ label: '北京市', city: '北京市' })
  expect(parsePlace('上海市/徐汇区')).toEqual({ label: '上海市/徐汇区', city: '上海市', district: '徐汇区' })
  expect(parsePlace('江苏省/苏州市/姑苏区')).toEqual({
    label: '江苏省/苏州市/姑苏区',
    city: '江苏省 / 苏州市',
    district: '姑苏区',
  })
  expect(parsePlace('江苏省 / 苏州市')).toEqual({ label: '江苏省 / 苏州市', city: '江苏省 / 苏州市' })
  for (const label of ['某园区 / 三层', 'A/B/C', '/临时/目录/', '旧地址 甲公司街道附近'])
    expect(parsePlace(label)).toEqual({ label })
})
it('同人多地多个角色，同一条地点和同一条指派必须分别满足交叉条件', () => {
  const state = createDefaultHubState('local')
  state.contacts = [{ name: '王工', id: 'a', tags: ['地点：甲省 / 青城市 / 东区', '地点：乙省 / 青城市 / 北区'] }]
  state.projects = ['stage-plan', 'stage-review'].map(
    (stageId, i) => ({ name: '甲', stageId, id: 'p' + i }) as HubProject,
  )
  state.contactAssignments = ['供应商', '施工方'].map((role, i) => ({
    id: 'a' + i,
    role,
    projectId: 'p' + i,
    kind: 'project',
    contactId: 'a',
  }))
  const { rows, roles } = placeIndex(state, true)
  const role = [...roles].find(([, label]) => label === '项目指派 · 供应商')![0]
  const people = (district: string, stage: string) =>
    filterPlaces(rows, { ...emptyFilters, city: '甲省 / 青城市', district, stage: 'stage:' + stage, role }).filter(
      (row) => row.kind === 'contact',
    )
  expect(people('北区', 'stage-plan')).toHaveLength(0)
  expect(people('东区', 'stage-review')).toHaveLength(0)
  expect(people('东区', 'stage-plan')[0]?.links).toEqual([
    { projectId: 'p0', stage: 'stage:stage-plan', contactId: 'a', roleKey: role },
  ])
})
