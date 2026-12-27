// @vitest-environment jsdom
import { cleanup, fireEvent, screen, waitFor } from '@testing-library/react'
import { afterEach, expect, it, vi } from 'vitest'
import type { HubState } from '../bridge/hub'
import { progressBasis } from './ProjectFields'
import { fixture, send, click, change } from './canvasFixture'

vi.mock('@tauri-apps/api/core', () => ({ invoke: vi.fn() }))
afterEach(() => { cleanup(); vi.clearAllMocks() })

const requests = (kind='update') => send.mock.calls.filter(([cmd])=>cmd==='hub_project_'+kind).map(([,args])=>args)
async function setup(configure?: (state: HubState) => void) {
  const {mount}=fixture()
  const original=send.getMockImplementation()!
  let state=await original('hub_state_read',{}) as HubState
  const saved=state.projects[0]!
  Object.assign(saved,{progressMode:'manual',progress:30,manualPercent:30,lifecycleStatus:'paused',progressBasis:'手动设定'})
  state.contacts=['甲','乙'].map((org,i)=>({name:'王工',org,id:'ct'+i,tags:[]}))
  configure?.(state)
  const options={error:''}
  send.mockImplementation(async(cmd,args)=>{
    if(['hub_project_update','hub_project_delete','hub_project_restore'].includes(cmd)) {
      if(options.error) throw {code:options.error}
      const {input} = args as {input:object}
      state={...state,revision:state.revision+1}
      if(cmd==='hub_project_update') state.projects=[{...state.projects[0]!,...input,
        ...('lifecycleStatus' in input ? {previousLifecycleStatus:state.projects[0]!.lifecycleStatus} : {})}]
      if(cmd==='hub_project_delete') Object.assign(state,{projects:[],removedProjects:[{id:'p',name:saved.name,removedAt:2000}]})
      if(cmd==='hub_project_restore') Object.assign(state,{projects:[saved],removedProjects:[]})
      return state
    }
    return original(cmd,args)
  })
  await mount()
  fireEvent.click(screen.getAllByRole('button',{name:/^项目/})[0]!)
  click('列表')
  return options
}
it('列表日期编辑绑定原修订，拒绝倒置，清空时传 null',async()=>{
  await setup()
  change('开始日期','2028-02-29')
  await waitFor(()=>expect(requests()[0]).toMatchObject({projectId:'p',input:{startDate:'2028-02-29'},guard:{spaceId:'s',expectedRevision:1,operationId:expect.any(String)}}))
  change('截止日期','2028-02-28')
  expect(requests()).toHaveLength(1)
  expect(screen.getByRole('alert').textContent).toContain('截止日期')
  change('开始日期','')
  await waitFor(()=>expect(requests()[1]).toMatchObject({input:{startDate:null},guard:{expectedRevision:2}}))
})
it('同名按联系人编号提交，手动滑动一次只写一次，不连带修改生命周期',async()=>{
  await setup()
  const owner=screen.getByLabelText('负责人')
  expect(owner.textContent).toMatch(/王工.*甲.*王工.*乙/)
  change('负责人','ct1')
  await waitFor(()=>expect(requests()[0]).toMatchObject({input:{ownerContactId:'ct1'}}))
  const slider=screen.getByLabelText('项目进度')
  fireEvent.change(slider,{target:{value:'55'}})
  fireEvent.change(slider,{target:{value:'70'}})
  expect(requests()).toHaveLength(1)
  fireEvent.keyUp(slider,{key:'ArrowRight'})
  await waitFor(()=>expect(requests()[1]).toMatchObject({input:{progress:70,progressMode:'manual'},guard:{expectedRevision:2}}))
  expect((screen.getByLabelText('项目状态') as HTMLSelectElement).value).toBe('paused')
  change('进度方式','byWeight')
  await waitFor(()=>expect(requests()[2]).toMatchObject({input:{progressMode:'byWeight'}}))
  expect((requests()[2] as {input:object}).input).toEqual({progressMode:'byWeight'})
})
it('移除前确认，撤销只恢复原项目，刷新修订后再恢复',async()=>{
  await setup()
  click('移除项目')
  expect(requests('delete')).toHaveLength(0)
  click('确认移除')
  fireEvent.click(await screen.findByRole('button',{name:'撤销移除'}))
  await screen.findByLabelText('项目状态')
  expect(requests('delete')[0]).toMatchObject({projectId:'p',guard:{expectedRevision:1}})
  expect(requests('restore')[0]).toMatchObject({projectId:'p',guard:{expectedRevision:2}})
  expect(send.mock.calls.some(([cmd])=>cmd==='hub_project_unlink_folder')).toEqual(false)
})
it('详情编辑期间收到项目新版本，保留文本、原修订和重载选择',async()=>{
  const {mount}=fixture()
  const original=send.getMockImplementation()!
  const state=await original('hub_state_read',{}) as HubState
  let refresh=false
  send.mockImplementation(async(cmd,args)=>{
    if (cmd==='hub_project_update') throw {code:'STALE_REVISION'}
    if (refresh && cmd==='hub_state_read') return {...state,revision:4,projects:[{...state.projects[0]!,name:'其他窗口项目'}]}
    return original(cmd,args)
  })
  await mount()
  fireEvent.click(screen.getByTitle('详情表单'))
  const name=screen.getByDisplayValue('档案项目')
  fireEvent.change(name,{target:{value:'本窗草稿'}})
  refresh=true
  window.dispatchEvent(new Event('folderweave-hub-roots-changed'))
  await screen.findByTitle('其他窗口项目')
  expect(screen.getByDisplayValue('本窗草稿')).toBeTruthy()
  fireEvent.blur(name)
  await screen.findByRole('button',{name:'刷新工作台'})
  expect(requests()[0]).toMatchObject({guard:{expectedRevision:1},input:{name:'本窗草稿'}})
  expect(screen.getByDisplayValue('本窗草稿')).toBeTruthy()
})

it('画布与详情遵循字段显示偏好，恢复后使用同一份成员数据', async () => {
  const { mount } = fixture()
  const original = send.getMockImplementation()!
  const state = await original('hub_state_read', {}) as HubState
  const project = state.projects[0]!
  Object.assign(project, { department: '平台建设', code: 'CODE-SENTINEL', dueDate: '2028-01-28' })
  project.members = [{ id: 'm', name: '成员哨兵', role: 'participant', note: '' }]
  state.prefs.fieldLabels = {
    department: { label: '建设单位', visibility: 'always' },
    code: { label: '项目编号', visibility: 'hidden' },
    startDate: { label: '开始日期', visibility: 'nonEmpty' },
    dueDate: { label: '计划交付日', visibility: 'always' },
    members: { label: '现场成员', visibility: 'hidden' },
  }
  let current = state
  send.mockImplementation((cmd, args) => cmd === 'hub_state_read' ? Promise.resolve(current) : original(cmd, args))
  await mount()
  expect(screen.getByLabelText('建设单位')).toHaveProperty('value', '平台建设')
  expect(screen.getByLabelText('计划交付日')).toHaveProperty('value', '2028-01-28')
  expect(screen.queryByDisplayValue('CODE-SENTINEL')).toBeNull()
  expect(screen.queryByText('CODE-SENTINEL')).toBeNull()
  expect(screen.queryByText('成员哨兵')).toBeNull()
  fireEvent.click(screen.getByTitle('详情表单'))
  expect(screen.getByLabelText('建设单位')).toHaveProperty('value', '平台建设')
  expect(screen.queryByLabelText('开始日期')).toBeNull()
  expect(screen.queryByText('成员哨兵')).toBeNull()
  current = { ...state, revision: 2, prefs: { ...state.prefs, fieldLabels: {} } }
  window.dispatchEvent(new Event('folderweave-hub-roots-changed'))
  expect(await screen.findByText('成员哨兵')).toBeTruthy()
  expect(screen.getByDisplayValue('CODE-SENTINEL')).toBeTruthy()
  expect(requests()).toHaveLength(0)
})
it('恢复记录冲突明确拒绝，不按回执未知重放，也不移走已移除的项目',async()=>{
  const options=await setup()
  click('移除项目')
  click('确认移除')
  await screen.findByRole('button',{name:'撤销移除'})
  options.error='PROJECT_RESTORE_CONFLICT'
  click('已移除')
  click('恢复项目')
  await screen.findByText(/项目或目录关联.*冲突/)
  expect(screen.queryByText('未能确认保存结果。')).toBeNull()
  expect(requests('restore')).toHaveLength(1)
  expect(screen.getByRole('button',{name:'恢复项目'})).toBeTruthy()
})
it('已归档与进度独立，设置和清除颜色只写本字段，四视图显示同一进度与依据',async()=>{
  await setup()
  change('项目颜色','#aabbcc')
  await waitFor(()=>expect(requests()[0]).toMatchObject({input:{color:'#AABBCC'}}))
  click('清除颜色')
  await waitFor(()=>expect(requests()[1]).toMatchObject({input:{color:null}}))
  change('项目状态','archived')
  await waitFor(()=>expect(requests()[2]).toMatchObject({input:{lifecycleStatus:'archived'}}))
  expect(screen.getByLabelText('项目状态').textContent).toContain('已暂停（归档前）')
  for (const view of ['卡片','列表','看板','时间轴']) {
    click(view)
    const content=document.querySelector('.hub-project-center')!.textContent
    expect(content).toContain('30%')
    expect(content).toContain('手动设定')
    expect(content).toContain('已归档')
  }
})
it('进度依据兼容旧项目，英文保留实际任务样本和业务阶段', async()=>{
  fixture()
  const state = await send.getMockImplementation()!('hub_state_read',{}) as HubState
  const project=state.projects[0]!
  expect(progressBasis(project,false)).toBe('Stage')
  expect(progressBasis({...project,manualProgress:true},false)).toBe('Manual')
  expect(progressBasis({...project,progressMode:'byStage',progressBasis:'按阶段计算：Planning 25%'},false)).toContain('Planning 25%')
  expect(progressBasis({...project,progressMode:'byTaskCount',progressBasis:'按任务数计算：已完成 1/2 项'},false)).toContain('1/2')
  expect(progressBasis({...project,progressMode:'byWeight',progressBasis:'按权重计算：加权完成 70%（总权重 4，共 2 项）'},false)).toMatch(/2 tasks.*4/)
})

it('负责人缺省沿用旧角色，显式清空后筛选和排序不再回退', async () => {
  const {mount}=fixture()
  const state=await send.getMockImplementation()!('hub_state_read',{}) as HubState
  const old=state.projects[0]!
  old.members=[{id:'m',name:'A经理',role:'owner',note:''}]
  state.contacts=[{id:'ct',name:'B经理',org:'乙方',tags:[]}]
  state.projects.push({...old,id:'cleared',name:'已清空项目',ownerContactId:null},
    {...old,id:'chosen',name:'已指定项目',ownerContactId:'ct'})
  await mount()
  fireEvent.click(screen.getAllByRole('button',{name:/^项目/})[0]!)
  click('列表')
  const rows=()=>Array.from(document.querySelectorAll('.hub-list-table tbody tr strong'), node=>node.textContent)
  click('负责人')
  expect(rows()).toEqual(['已指定项目','档案项目','已清空项目'])
  change('按负责人筛选','legacy:A经理')
  expect(rows()).toEqual(['档案项目'])
  change('按负责人筛选','ct')
  expect(rows()).toEqual(['已指定项目'])
})

it('空通讯录可直接清空旧负责人，不把旧角色或无效选项写成联系人', async () => {
  await setup(state => {
    state.contacts = []
    state.projects[0]!.members = [{ id:'m', name:'任职人甲', role:'owner', note:'' }]
  })
  const select = screen.getByLabelText('负责人') as HTMLSelectElement
  const legacy = select.selectedOptions[0]!
  expect(legacy.textContent).toContain('任职人甲')
  expect(legacy.value).not.toBe('')
  expect(legacy.disabled).toBe(true)
  expect(Array.from(select.options).find(option => option.value === '')?.textContent).toBe('未指定负责人')
  change('负责人', legacy.value)
  change('负责人', 'forged')
  expect(requests()).toHaveLength(0)
  change('负责人', '')
  await waitFor(() => expect(select.selectedOptions[0]?.textContent).toBe('未指定负责人'))
  expect(requests()).toHaveLength(1)
  expect((requests()[0] as {input:object}).input).toEqual({ownerContactId:null})
  expect(requests()[0]).toMatchObject({projectId:'p',guard:{expectedRevision:1}})
  expect(select.textContent).not.toContain('任职人甲')
  expect((screen.getByLabelText('按负责人筛选') as HTMLSelectElement).options).toHaveLength(1)
})

it.each([
  ['清空负责人', '负责人', '', 'all', '2028'],
  ['改派负责人', '负责人', 'ct1', 'all', '2028'],
  ['更换年度', '截止日期', '2029-03-01', 'ct0', 'all'],
] as const)('唯一项目%s后只复位已失效的筛选，四种视图继续显示项目', async (_, field, next, owner, year) => {
  await setup(state => {
    Object.assign(state.projects[0]!, {ownerContactId:'ct0', dueDate:'2028-03-01'})
  })
  change('按负责人筛选','ct0')
  change('按年度筛选','2028')
  change('按阶段筛选','stage-plan')
  change(field,next)
  await waitFor(() => expect((screen.getByLabelText(field) as HTMLInputElement).value).toBe(next))
  expect((screen.getByLabelText('按负责人筛选') as HTMLSelectElement).value).toBe(owner)
  expect((screen.getByLabelText('按年度筛选') as HTMLSelectElement).value).toBe(year)
  expect((screen.getByLabelText('按阶段筛选') as HTMLSelectElement).value).toBe('stage-plan')
  for (const view of ['列表','卡片','看板','时间轴']) {
    click(view)
    expect(document.querySelector('.hub-project-center')!.textContent).toContain('档案项目')
  }
  expect(requests()).toHaveLength(1)
})

it('项目阶段选项移除后恢复全部阶段，不改变仍有效的负责人筛选', async () => {
  await setup(state => { state.projects[0]!.ownerContactId='ct0' })
  change('按负责人筛选','ct0')
  change('按阶段筛选','stage-plan')
  const original=send.getMockImplementation()!
  const next=structuredClone(await original('hub_state_read',{}) as HubState)
  next.revision++
  next.projects[0]!.stageId='stage-progress'
  next.prefs.stages=next.prefs.stages.filter(s=>s.id!=='stage-plan')
  send.mockResolvedValueOnce(next)
  window.dispatchEvent(new Event('folderweave-hub-roots-changed'))
  await waitFor(()=>expect((screen.getByLabelText('项目阶段') as HTMLSelectElement).value).toBe('stage-progress'))
  expect((screen.getByLabelText('按阶段筛选') as HTMLSelectElement).value).toBe('all')
  expect((screen.getByLabelText('按负责人筛选') as HTMLSelectElement).value).toBe('ct0')
})

it('切换表头排序后下拉显示同一列，避免显示最近修改却按其他字段排序', async () => {
  await setup()
  const sort = screen.getByLabelText('排序方式') as HTMLSelectElement
  for (const [label,key] of [['负责人','owner'],['编号','code'],['开始日期','startDate']] as const) {
    click(label)
    expect(sort.value).toBe(key)
  }
})

it('项目按地区进入画布，旧地点不重写，手填省市区保存原修订', async()=>{
 await setup(state=>{state.projects[0]!.location='旧街道 / 仓库一层'})
 click('按地区')
 fireEvent.click(screen.getByText('档案项目',{selector:'.place-result strong'}))
 const field=await screen.findByLabelText('地点') as HTMLInputElement
 expect(field.value).toBe('旧街道 / 仓库一层')
 expect(field.placeholder).toContain('省 / 市 / 区县')
 fireEvent.blur(field)
 expect(requests()).toHaveLength(0)
 change('地点','安徽省 / 宿州市 / 埇桥区')
 fireEvent.blur(field)
 await waitFor(()=>expect(requests()[0]).toMatchObject({projectId:'p',input:{location:'安徽省 / 宿州市 / 埇桥区'},guard:{expectedRevision:1}}))
})
