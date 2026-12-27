// @vitest-environment jsdom
import { act, cleanup, fireEvent, screen, within } from '@testing-library/react'
import { afterEach, expect, it, vi } from 'vitest'
import { fixture, send, change, click } from './canvasFixture'
import type { FolderQuery } from '../bridge/hubFolderPage'

vi.mock('@tauri-apps/api/core', () => ({ invoke: vi.fn() }))
afterEach(() => { cleanup(); send.mockReset() })
const calls = (key: string) => send.mock.calls.filter(([cmd]) => cmd === 'hub_transfer_' + key)
const scope = { spaceId: 's', projectId: 'p', folderId: 'f1' }
const source = { projectId: 'p', folderId: 'f1' }
const names = ['文档3.txt', '文档1.txt', '文档2.txt']
const route = (name: string) => ({ ...source, relPath: [name] })
async function setup(mode: 'manage' | 'organize' = 'manage', entries = names, ordered = true) {
  const app = fixture()
  const fallback = send.getMockImplementation()!
  const options = { fail: '', bad: '', conflict: false, pending: false, reverse: false, status: 'completed' }
  send.mockImplementation(async (cmd, args) => {
    if (cmd === 'hub_folder_page') {
      const { query: q } = args as { query: FolderQuery }
      if (q.folderId !== 'f1') return fallback(cmd, args)
      const endpoint = (stableId: string, kind = 'file') => ({ ...scope, kind, stableId, catalogRevision: 'catalog' })
      return { folderId: 'f1', relPath: [], scope: 'direct', snapshotId: 'abc', offset: 0, complete: true,
        totalCount: 3, fileCount: 3, folderCount: 0, groupBy: 'none', groupKey: null, types: [{key:'doc', label:'文档', count:3}],
        groups: [], matchedCount: 3, truncated: false, orderRootId: ordered || q.includeOrder ? 'root' : undefined,
        orderProof: q.includeOrder ? { root: endpoint('root','folder'), members:entries.map(n => endpoint(n)) } : undefined,
        entries:entries.map((name,i) => ({name,kind:'file',relPath:[name],ext:name.split('.').at(-1),sizeBytes:10,modifiedAt:entries===names?null:1711000000,childCount:null,...(ordered || q.includeOrder ? {rank:i+1,stableId:name} : {})})) }
    }
    if (cmd === 'hub_transfer_history') return [{ batchId:'batch', action:'rename', count:2, batchRename:true,
      reverse:options.reverse, status:options.status, createdAt:10 }]
    if (cmd === 'hub_transfer_preview') {
      if (options.fail) throw { code:options.fail }
      const { query } = args as { query:{action:string;newNames?:string[]} }
      const reverse = query.action==='undo' || options.reverse
      const items = (query.newNames ?? ['01 A.txt','02 B.txt']).map((name,i) => ({
        source:route((query as { sources?: {relPath:string[]}[] }).sources?.[i]?.relPath[0] ?? names[i]!), destination:route(name), name, size:10, completed:query.action==='resume' && i===0,
        crossVolume:false, conflict: i===1 && options.conflict ? 'TARGET_EXISTS' : null,
      }))
      if (options.bad==='names') items[0]!.name = '替换.txt'
      if (options.bad==='order') items.reverse()
      return { batchRename:options.bad!=='flag', batchId:'batch', previewId:'proof', operation:'rename',
        action:query.action, reverse, rebindings:[], items, requiresApfsAck:true, requiresSnapshot:!reverse,
        initializePrivateProject:!reverse, impact:{ references:2,links:3,todos:1,versionGroups:0 },canApply:!options.conflict }
    }
    if (cmd === 'hub_transfer_apply') {
      if (options.pending) throw { code:'TRANSFER_PENDING' }
      return {...await fallback('hub_state_read',{}) as object, revision:2}
    }
    return fallback(cmd,args)
  })
  await app.mount(mode)
  return options
}
function menu() {
  fireEvent.contextMenu(document.querySelector('.hub-pcanvas-folder-toggle')!)
  return screen.getByRole('menuitem',{name:/批量编号与改名/})
}
const editor = () => within(screen.getByRole('region',{ name:'批量编号与改名' }))
async function open() {
  fireEvent.click(menu())
  fireEvent.click(await editor().findByText('全选'))
}
const preview = () => act(async () => { click('预演批量改名') })
it('按已核实分支顺序选择、补零、逐项更名，排除未变化项，快照及 APFS 两项确认才提交整批', async () => {
  await setup()
  await open()
  change('起始编号','8')
  change('补零位数','3')
  change('前缀','送审-')
  change('后缀','-稿')
  change('新名称 · 文档1.txt','正文.txt')
  change('新名称 · 文档2.txt','文档2.txt')
  await preview()
  expect(calls('preview')[0]?.[1]).toEqual({version:1,session:'session',query:{spaceId:'s',expectedRevision:1,
    action:'batchRename',sources:names.slice(0,2).map(name=>({...route(name),catalogRevision:'catalog'})),
    newNames:['送审-008 文档3-稿.txt','正文.txt']}})
  expect(calls('apply')).toHaveLength(0)
  expect(screen.getByText(/执行前将创建保护快照/)).toBeTruthy()
  fireEvent.click(screen.getByLabelText(/我已了解 APFS/))
  expect(screen.getByText('确认批量改名 2 项').hasAttribute('disabled')).toBe(true)
  fireEvent.click(screen.getByLabelText(/同意.*本机私有/))
  await act(async () => { click('确认批量改名 2 项') })
  expect(calls('apply')).toHaveLength(1)
  expect(calls('apply')[0]?.[1]).toMatchObject({previewId:'proof',confirmed:true,apfsAcknowledged:true,
    initializePrivateProject:true,guard:{spaceId:'s',expectedRevision:1}})
})

it('根首屏在途时顺序与真实改名都禁用，核实后同一菜单自动恢复，折叠仍可进入', async () => {
  const { mount } = fixture()
  const original = send.getMockImplementation()!
  let resolve!: () => void
  send.mockImplementation(async(cmd,args) => {
    if (cmd === 'hub_project_folder_entries' && (args as {folderId:string}).folderId === 'f1') {
      await new Promise<void>(accept => { resolve = accept })
    }
    return original(cmd,args)
  })
  await mount('manage')
  fireEvent.contextMenu(document.querySelector('.hub-pcanvas-folder-toggle')!)
  const order = () => screen.getByRole('menuitem',{name:/顺序与编号/})
  const batch = () => screen.getByRole('menuitem',{name:/批量编号与改名/})
  expect(order().hasAttribute('disabled')).toBe(true)
  expect(batch().hasAttribute('disabled')).toBe(true)
  await act(async () => resolve())
  expect(order().hasAttribute('disabled')).toBe(false)
  expect(batch().hasAttribute('disabled')).toBe(false)
  fireEvent.keyDown(window,{key:'Escape'})
  fireEvent.click(document.querySelector('.hub-pcanvas-folder-toggle')!)
  expect(menu().hasAttribute('disabled')).toBe(false)
})

it('整理模式允许画布顺序，禁止真实改名', async () => {
  await setup('organize')
  expect(menu().hasAttribute('disabled')).toBe(true)
  expect(screen.getByRole('menuitem',{name:/顺序与编号/}).hasAttribute('disabled')).toBe(false)
})
it('批内重名禁止送出，允许互换；外来冲突只看冲突再返回修改，重新预演时取消先前同意', async () => {
  const o = await setup()
  await open()
  change('新名称 · 文档1.txt','文档3.txt')
  change('新名称 · 文档2.txt','文档3.txt')
  await preview()
  expect(calls('preview')).toHaveLength(0)
  change('新名称 · 文档2.txt','文档2.txt')
  change('新名称 · 文档3.txt','文档1.txt')
  o.conflict = true
  await preview()
  expect(calls('preview')[0]?.[1]).toMatchObject({query:{newNames:['文档1.txt','文档3.txt']}})
  expect(editor().getByText('确认批量改名 2 项').hasAttribute('disabled')).toBe(true)
  fireEvent.click(editor().getByLabelText('只看冲突'))
  expect(editor().getAllByRole('row')).toHaveLength(2)
  click('返回修改')
  expect((editor().getByLabelText('新名称 · 文档1.txt') as HTMLInputElement).value).toBe('文档3.txt')
  o.conflict = false
  await preview()
  fireEvent.click(editor().getByLabelText(/我已了解 APFS/))
  click('返回修改')
  await preview()
  expect((editor().getByLabelText(/我已了解 APFS/) as HTMLInputElement).checked).toBe(false)
  click('取消文件操作')
  expect(calls('apply')).toHaveLength(0)
})
it.each(['order','names','flag'])('原生回执篡改 %s 时拒绝确认', async bad => {
  const o = await setup()
  await open()
  o.bad = bad
  await preview()
  expect(screen.getByText(/无法核对预演内容/)).toBeTruthy()
  expect(screen.queryByText(/确认批量改名/)).toBeNull()
  expect(calls('apply')).toHaveLength(0)
})
it('预演后撤权，旧名称、确认票和迟到回执不可复用', async () => {
  await setup()
  await open()
  await preview()
  expect(editor().getByText('确认批量改名 3 项')).toBeTruthy()
  await act(async () => window.dispatchEvent(new Event('folderweave-hub-roots-changed')))
  expect(screen.queryByRole('region',{name:'批量编号与改名'})).toBeNull()
  expect(screen.queryByText('01 文档3.txt')).toBeNull()
  expect(calls('apply')).toHaveLength(0)
})
it.each(['completed','pending','undone'])('文件记录批量改名 %s 逐项列出正确方向，支持撤销、续办、重做', async status => {
  const o = await setup()
  o.status = status
  o.reverse = status==='pending'
  fireEvent.click(screen.getByTitle('文件操作记录'))
  const caption = status==='completed'?'撤销':status==='pending'?'继续':'重做'
  await screen.findByText(/批量改名 × 2/)
  await act(async () => { click('预演'+caption) })
  expect(calls('preview')[0]?.[1]).toMatchObject({query:{batchId:'batch',action:status==='completed'?'undo':status==='pending'?'resume':'redo'}})
  const cells = within(document.querySelector('.hub-batch-table')!).getAllByRole('cell')
  expect(cells[0]?.textContent).toBe(status==='undone'?'文档3.txt':'01 A.txt')
  expect(cells[1]?.textContent).toBe(status==='undone'?'01 A.txt':'文档3.txt')
  if (status==='pending') expect(cells[2]?.textContent).toContain('已完成')
  expect(calls('apply')).toHaveLength(0)
})
it('跨目录选择不可直接预演，普通单分支保留画布选区顺序', async () => {
  await setup()
  const pick = (name:string) => fireEvent.click(screen.getByTitle(name),{ctrlKey:true})
  pick('文档2.txt')
  pick('文档3.txt')
  fireEvent.contextMenu(screen.getByTitle('文档2.txt'))
  fireEvent.click(screen.getByRole('menuitem',{name:/批量编号与改名/}))
  await editor().findByText('全选')
  await preview()
  expect(calls('preview')[0]?.[1]).toMatchObject({query:{newNames:['01 文档3.txt','02 文档2.txt']}})
  click('取消文件操作')
  pick('合同.txt')
  fireEvent.contextMenu(screen.getByTitle('合同.txt'))
  expect(screen.getByRole('menuitem',{name:/批量编号与改名/}).hasAttribute('disabled')).toBe(true)
})

it('普通模板替换原名、项目、字节数和序号，字面查找不运行输入的正则', async () => {
  await setup()
  await open()
  change('查找文本','.*')
  change('替换为','错误替换')
  change('名称模板','{project}_{number}_{name}_{size}')
  expect((editor().getByLabelText('新名称 · 文档1.txt') as HTMLInputElement).value).toBe('档案项目_02_文档1_10.txt')
  change('名称模板','{date}-{name}')
  expect(editor().getByText('预演批量改名').hasAttribute('disabled')).toBe(true)
  expect(calls('preview')).toHaveLength(0)
})
it('同名占用可修正，来源变化后停止并撤掉旧表单及确认', async () => {
  const o = await setup()
  await open()
  o.fail='TARGET_EXISTS'
  change('前缀','已核实')
  await preview()
  expect(editor().getByText('目标同名占用')).toBeTruthy()
  expect(editor().getByDisplayValue('已核实')).toBeTruthy()
  o.fail='SOURCE_CHANGED'
  await preview()
  expect(screen.getByText(/文件或工作台已变化/)).toBeTruthy()
  expect(screen.queryByLabelText('新名称 · 文档3.txt')).toBeNull()
  expect(calls('apply')).toHaveLength(0)
})

it('单文件入口只选中明确目标，重新取证时同名换件立即停止', async () => {
  await setup()
  const original = send.getMockImplementation()!
  const choose = () => {
    fireEvent.contextMenu(screen.getByTitle('文档1.txt'))
    fireEvent.click(screen.getByRole('menuitem',{name:/批量编号与改名/}))
  }
  choose()
  await editor().findByText('全选')
  expect(editor().getByLabelText('新名称 · 文档1.txt')).toBeTruthy()
  expect(editor().queryByLabelText('新名称 · 文档3.txt')).toBeNull()
  click('取消文件操作')
  send.mockImplementation(async (cmd,args) => {
    const data = await original(cmd,args)
    if (cmd === 'hub_folder_page' && (args as {query:FolderQuery}).query.includeOrder) {
      const {entries,orderProof} = data as {entries:{stableId:string}[],orderProof:{members:{stableId:string}[]}}
      entries[1]!.stableId = orderProof.members[1]!.stableId = 'replacement'
    }
    return data
  })
  choose()
  expect(await screen.findByText(/文件或工作台已变化/)).toBeTruthy()
  expect(calls('preview')).toHaveLength(0)
})

it('确认中断只读取操作记录，明确预演继续后才允许新确认', async () => {
  const o = await setup()
  await open()
  await preview()
  o.pending=true
  o.status='pending'
  fireEvent.click(editor().getByLabelText(/我已了解 APFS/))
  fireEvent.click(editor().getByLabelText(/同意.*本机私有/))
  await act(async () => {click('确认批量改名 3 项')})
  expect(await screen.findByText('预演继续')).toBeTruthy()
  expect(calls('apply')).toHaveLength(1)
  expect(calls('preview')).toHaveLength(1)
  await act(async () => {click('预演继续')})
  expect(calls('preview')[1]?.[1]).toMatchObject({query:{action:'resume',batchId:'batch'}})
  expect(screen.getByText('确认继续批量改名 2 项').hasAttribute('disabled')).toBe(true)
})

const photos = ['IMG_03.JPG','IMG_01.jpg','合同.jpeg']
const photoRules = photos.map((name,i) => ({ stableId:name, stem:['现场-3','现场-1','合同'][i]!,
  capturedOn:['2024-02-29','2023-03-01',null][i],ruleProof:String(i+1).repeat(64) }))
async function setupRules() {
  await setup('manage',photos)
  const base = send.getMockImplementation()!
  const run = vi.fn(async () : Promise<unknown> => ({items:photoRules}))
  send.mockImplementation(async (cmd,args) => cmd === 'hub_batch_rename_rules' ? run() : base(cmd,args))
  await open()
  fireEvent.click(editor().getByText('文本替换与变量'))
  return run
}
const checkRules = () => act(async () => { click('核实规则') })
const enableRegex = () => {
  fireEvent.click(editor().getByLabelText('使用正则表达式'))
  change('查找文本','^IMG_0*([1-9]+)$')
  change('替换为','现场-$1')
}
it('正则规则仅显式核实，原生回执按稳定身份绑定，未变化项不携带凭据', async () => {
  const run = await setupRules()
  enableRegex()
  run.mockResolvedValue({items:photoRules.map(r=>({...r,capturedOn:null}))})
  change('名称模板','{name}')
  expect(run).not.toHaveBeenCalled()
  expect(editor().getByText('预演批量改名').hasAttribute('disabled')).toBe(true)
  await checkRules()
  expect(send.mock.calls.find(([cmd])=>cmd==='hub_batch_rename_rules')?.[1]).toEqual({
    version:1,session:'session',query:{spaceId:'s',expectedRevision:1,
      sources:photos.map(name=>({...route(name),catalogRevision:'catalog'})),
      pattern:'^IMG_0*([1-9]+)$',replacement:'现场-$1',captureDate:false}
  })
  expect(editor().getByDisplayValue('现场-3.JPG')).toBeTruthy()
  await preview()
  expect(calls('preview')[0]?.[1]).toMatchObject({ query:{
    newNames:['现场-3.JPG','现场-1.jpg'], ruleProofs:[photoRules[0]!.ruleProof,photoRules[1]!.ruleProof] } })
  expect(calls('apply')).toHaveLength(0)
})

const withoutDates = photoRules.map(r => ({...r,capturedOn:null}))
const unchanged = photoRules.map(r => ({...r,stem:r.stableId.slice(0,r.stableId.lastIndexOf('.'))}))

it('拍摄日使用 JPEG 原始日期，缺失不猜修改时间，取消无日期文件后重新核实', async () => {
  const run = await setupRules()
  run.mockResolvedValueOnce({items:unchanged}).mockResolvedValueOnce({items:unchanged.slice(0,2)})
  change('名称模板','{拍摄日} {name}')
  await checkRules()
  const first = send.mock.calls.find(([cmd])=>cmd==='hub_batch_rename_rules')?.[1]
  expect(first).toMatchObject({query:{captureDate:true}})
  expect((first as {query:object}).query).not.toHaveProperty('pattern')
  expect(editor().getByDisplayValue('2024-02-29 IMG_03.JPG')).toBeTruthy()
  expect(editor().getByText('缺少拍摄日')).toBeTruthy()
  await preview()
  expect(calls('preview')).toHaveLength(0)
  fireEvent.click(editor().getByLabelText('合同.jpeg'))
  expect(editor().queryByDisplayValue('2024-02-29 IMG_03.JPG')).toBeNull()
  await checkRules()
  await preview()
  expect(calls('preview')[0]?.[1]).toMatchObject({query:{ruleProofs:[photoRules[0]!.ruleProof,photoRules[1]!.ruleProof],
    newNames:['2024-02-29 IMG_03.JPG','2023-03-01 IMG_01.jpg']}})
})
it('拍摄日与正则规则可组合，选择变更、规则变更均丢弃旧证明，不接收迟到成功或失败', async () => {
  const run = await setupRules()
  enableRegex()
  change('名称模板','{capturedOn}-{name}')
  let finish!: (value:unknown)=>void
  run.mockImplementationOnce(()=>new Promise(resolve=>{ finish=resolve }))
  fireEvent.click(editor().getByLabelText('合同.jpeg'))
  click('核实规则')
  change('替换为','')
  run.mockResolvedValueOnce({items:photoRules.slice(0,2)})
  await checkRules()
  expect(editor().getByDisplayValue('2024-02-29-现场-3.JPG')).toBeTruthy()
  await act(async () => finish({items:[]}))
  expect(editor().getByDisplayValue('2024-02-29-现场-3.JPG')).toBeTruthy()
  change('前缀','补-')
  expect(editor().queryByDisplayValue('2024-02-29-现场-3.JPG')).toBeNull()
  expect(editor().getByText('预演批量改名').hasAttribute('disabled')).toBe(true)
  await preview()
  expect(calls('preview')).toHaveLength(0)
  expect(send.mock.calls.filter(([cmd])=>cmd==='hub_batch_rename_rules')[1]?.[1]).toMatchObject({
    query:{captureDate:true,replacement:''}})
})
it.each(['identity','date','proof','count','stem'])('规则核实拒绝错误来源或格式 %s，不能发送改名', async bad => {
  const run = await setupRules()
  enableRegex()
  change('前缀','{拍摄日}')
  const items = structuredClone(photoRules)
  if (bad==='identity') items.reverse()
  if (bad==='date') items[0]!.capturedOn = '2023-02-29'
  if (bad==='proof') items[0]!.ruleProof = items[1]!.ruleProof
  if (bad==='count') items.pop()
  if (bad==='stem') items[0]!.stem = '/private/path'
  run.mockResolvedValueOnce({items})
  await checkRules()
  expect(screen.getByText(/无法核对预演内容/)).toBeTruthy()
  expect(screen.queryByText('预演批量改名')).toBeNull()
  expect(calls('preview')).toHaveLength(0)
})
it('规则核实检查 UTF-8 字节上限、原生错误不丢表达式，失败后改为普通文本不附带旧证据', async () => {
  const run = await setupRules()
  enableRegex()
  change('查找文本','文'.repeat(86))
  await checkRules()
  expect(run).not.toHaveBeenCalled()
  change('查找文本','[abc')
  run.mockRejectedValueOnce({code:'INVALID_REGEX',message:'/secret/file'})
  await checkRules()
  expect(editor().getByText(/正则表达式无效/)).toBeTruthy()
  expect(editor().getByDisplayValue('[abc')).toBeTruthy()
  expect(screen.queryByText(/secret/)).toBeNull()
  change('查找文本','(a+)')
  run.mockRejectedValueOnce({code:'RULE_LIMIT'})
  await checkRules()
  expect(editor().getByText(/规则过长/)).toBeTruthy()
  run.mockResolvedValueOnce({items:withoutDates})
  await checkRules()
  fireEvent.click(editor().getByLabelText('使用正则表达式'))
  expect(editor().queryByText('核实规则')).toBeNull()
  await preview()
  const q = (calls('preview')[0]?.[1] as {query:{newNames:string[]}}).query
  expect(q).not.toHaveProperty('ruleProofs')
  expect(q.newNames[0]).toBe('01 IMG_03.JPG')
})
it('规则核实后撤权与取消丢弃在途回执，禁止同名原件降级', async () => {
  const run = await setupRules()
  enableRegex()
  let finish!: (value:unknown)=>void
  run.mockImplementationOnce(()=>new Promise(resolve=>{finish=resolve}))
  click('核实规则')
  await act(async () => window.dispatchEvent(new Event('folderweave-hub-roots-changed')))
  await act(async () => finish({items:withoutDates}))
  expect(screen.queryByText('预演批量改名')).toBeNull()
  expect(screen.queryByDisplayValue('01 现场-3.JPG')).toBeNull()
  expect(calls('preview')).toHaveLength(0)
})

it('普通页没有旧身份时不将选区转给同名件，必须在重新核实的列表明确选择', async () => {
  await setup('manage', names, false)
  for (const name of names.slice(0,2)) fireEvent.click(screen.getByTitle(name),{ctrlKey:true})
  const base = send.getMockImplementation()!
  send.mockImplementation(async (cmd,args) => {
    const data = await base(cmd,args)
    if (cmd === 'hub_folder_page' && (args as {query:FolderQuery}).query.includeOrder) {
      const {entries,orderProof} = data as {entries:{stableId:string}[],orderProof:{members:{stableId:string}[]}}
      entries[0]!.stableId = orderProof.members[0]!.stableId = 'replacement'
    }
    return data
  })
  fireEvent.contextMenu(screen.getByTitle(names[0]!))
  fireEvent.click(screen.getByRole('menuitem',{name:/批量编号与改名/}))
  await editor().findByText('全选')
  expect(editor().getByText(/已选 0\/100/)).toBeTruthy()
  expect(editor().getByText(/请重新选择/)).toBeTruthy()
  await preview()
  expect(calls('preview')).toHaveLength(0)
  fireEvent.click(editor().getByLabelText(names[1]!))
  await preview()
  expect(calls('preview')[0]?.[1]).toMatchObject({query:{newNames:['01 文档1.txt']}})
})

it('无拍摄日的手填名称保留且仍须取证，清空覆盖后重新按模板阻断', async () => {
  const run = await setupRules()
  run.mockResolvedValue({items:unchanged})
  change('新名称 · 合同.jpeg','签字页.jpeg')
  change('名称模板','{拍摄日} {name}')
  await preview()
  expect(calls('preview')).toHaveLength(0)
  await checkRules()
  expect(editor().getByDisplayValue('签字页.jpeg')).toBeTruthy()
  expect(editor().queryByText('缺少拍摄日')).toBeNull()
  await preview()
  expect(calls('preview')[0]?.[1]).toMatchObject({query:{
    newNames:['2024-02-29 IMG_03.JPG','2023-03-01 IMG_01.jpg','签字页.jpeg'],ruleProofs:unchanged.map(r=>r.ruleProof)}})
  click('返回修改')
  click('恢复规则名称')
  expect(editor().getByText('缺少拍摄日')).toBeTruthy()
  await preview()
  expect(calls('preview')).toHaveLength(1)
})

it.each(['主编号','手序编号','普通页已预览','同名换件','过期目录','编号串行','规则回执误用主编号'])('手排别名和已预览文件严格对应，%s', async scenario => {
  await setup('manage', names, scenario !== '普通页已预览')
  const base = send.getMockImplementation()!
  const name = names[0]!
  const current = 'current-3'
  const good = scenario === '主编号' || scenario === '手序编号' || scenario === '普通页已预览'
  send.mockImplementation(async (cmd,args) => {
    if (cmd === 'hub_target_resolve') return {
      ...scope, kind:'file', relPath:[name], revision:1, catalogRevision:scenario==='过期目录'?'past':'catalog',
      stableId:scenario==='同名换件'?'replacement':scenario==='手序编号'?name:current,
    }
    if (cmd === 'hub_project_file_preview') return { ...route(name), kind:'text', name, text:'别名正文',
      warnings:[],pages:[],rows:[],archiveEntries:[],sizeBytes:10,ext:'txt' }
    if (cmd === 'hub_batch_rename_rules') return {items:[{stableId:scenario==='规则回执误用主编号'?current:name,
      capturedOn:null,stem:'归档',ruleProof:'a'.repeat(64)}]}
    const data = await base(cmd,args)
    if (cmd === 'hub_folder_page' && (args as {query:FolderQuery}).query.includeOrder) {
      const {entries} = data as {entries:{currentStableId?:string}[]}
      entries[0]!.currentStableId = current
      if (scenario==='编号串行') entries[1]!.currentStableId = current
    }
    return data
  })
  const item = screen.getByTitle(name)
  fireEvent.click(item)
  await screen.findByText('别名正文')
  fireEvent.contextMenu(item)
  fireEvent.click(screen.getByRole('menuitem',{name:/批量编号与改名/}))
  if (!good && scenario!=='规则回执误用主编号') {
    await screen.findByText(/文件或工作台已变化|无法核实|身份已变化/)
    expect(screen.queryByRole('region',{name:'批量编号与改名'})).toBeNull()
    expect(calls('preview')).toHaveLength(0)
    return
  }
  await editor().findByLabelText('新名称 · '+name)
  fireEvent.click(editor().getByText('文本替换与变量'))
  enableRegex()
  await checkRules()
  if (!good) {
    expect(screen.getByText(/无法核对预演内容/)).toBeTruthy()
    expect(calls('preview')).toHaveLength(0)
    return
  }
  await preview()
  expect(calls('preview')[0]?.[1]).toMatchObject({query:{newNames:['01 归档.txt'],ruleProofs:['a'.repeat(64)]}})
})
