// @vitest-environment jsdom
import { act, cleanup, fireEvent, screen } from '@testing-library/react'
import { afterEach, expect, it, vi } from 'vitest'
import { change, click, fixture, send } from '../canvasFixture'

vi.mock('@tauri-apps/api/core', () => ({ invoke: vi.fn() }))
afterEach(() => { cleanup(); send.mockReset() })
const calls = (cmd:string) => send.mock.calls.filter(([c])=>c==='hub_'+cmd)
const source = {projectId:'p',folderId:'f1',relPath:['V2.txt']}
const output = {projectId:'p',folderId:'f2',relPath:['归档','V3.txt']}
const disabled = (button:string) => (screen.getByRole('button',{name:button}) as HTMLButtonElement).disabled

async function setup(mode:'manage'|'organize'|'readOnly'='manage', kind='hub') {
  const {mount,meta} = fixture()
  if(kind==='hidden') meta().nodeStyles['f1::V2.txt']={
    hidden:true,pinned:false,note:'',color:null,sortMode:null,versionStatus:null,
  }
  const base = send.getMockImplementation()!
  const flags = {fail:'',bad:'',conflict:'',done:false,pending:false}
  const group = {id:'g',name:'会签',source:kind==='project'?'project':'hub',members:['b','a'],timeline:['a','b'],
    conflict:kind==='conflict',finalId:'b',finalAvailable:true,deliveryId:kind==='conflict'?null:'b',history:[]}
  send.mockImplementation(async(cmd,args)=>{
    const {query:q} = args as {query:{jobId:string;sources?:[typeof source];action:string;newName:string;destination?:typeof output;selector:{relPath:string[]}}}
    if(cmd==='hub_versions_cancel') return true
    if(cmd==='hub_versions_read') {
      const ids = flags.done?['a','b','c']:['a','b']
      return {jobId:q.jobId,generation:'gen',projectId:'p',spaceId:'s',revision:flags.done?2:1,offset:0,nextOffset:null,
        unavailable:[],suggestions:[],files:ids.map((id,i)=>({folderId:i===2?'f2':'f1',stableId:id,relPath:i===2?output.relPath:['V'+(i+1)+'.txt'],
          catalogRevision:'left',modifiedMs:30+i,size:10})), groups:[{...group,members:ids,timeline:ids,continuations:flags.done?
          [{baseId:'b',recordId:'c',reason:'核对会签页',feedbackSource:'现场会议',atMs:12345}]:[]}]}
    }
    if(cmd==='hub_target_resolve')return {...await base(cmd,args) as object,relPath:q.selector.relPath,catalogRevision:'right'}
    if(cmd==='hub_transfer_preview') {
      const resume=q.action==='resume'
      const destination=resume?output:{...q.destination!,relPath:[...q.destination!.relPath,q.newName]}
      return {action:q.action,operation:'copy',continuation:flags.bad!=='flag',previewId:'proof',batchId:'batch',reverse:false,
        rebindings:[],canApply:!flags.conflict,items:[{source:flags.bad==='source'?{...source,folderId:'f2'}:q.sources?.[0]??source,
          destination:flags.bad==='path'?source:destination,name:destination.relPath.at(-1),size:10,crossVolume:true,
          completed:resume,conflict:flags.conflict||null}]}
    }
    if(cmd==='hub_transfer_apply') {
      if(flags.fail)throw {code:flags.fail}
      flags.done=true
      return {...await base('hub_state_read',{}) as object,revision:2}
    }
    if(cmd==='hub_transfer_history') return [{batchId:'batch',count:1,createdAt:10,action:'copy',reverse:false,continuation:true,
      status:flags.pending?'pending':'completed'}]
    return base(cmd,args)
  })
  await mount(mode)
  if(kind==='hidden-all') meta().hiddenExts=['TXT']
  const open=async()=>{
    click('版本组')
    fireEvent.click(await screen.findByRole('button',{name:/^展开 /}))
  }
  return {open,flags}
}
async function preview() {
  click('续写新版本')
  expect((screen.getByLabelText('基准版本') as HTMLSelectElement).value).toBe('b')
  change('目标目录','f2')
  change('相对目录','归档')
  change('修改理由','核对会签页')
  change('意见来源','现场会议')
  change('新文件名','V3.txt')
  await act(async()=>{click('预演续写')})
}

it('优先定稿，跨根续写仅在确认后追加，回读来源并保持原定稿',async()=>{
  const {open}=await setup()
  await open()
  await preview()
  expect(calls('transfer_preview')[0]?.[1]).toMatchObject({query:{spaceId:'s',expectedRevision:1,action:'copy',
    sources:[{...source,catalogRevision:'left'}],destination:{projectId:'p',folderId:'f2',relPath:['归档'],catalogRevision:'right'},
    newName:'V3.txt',continuation:{groupId:'g',baseId:'b',reason:'核对会签页',feedbackSource:'现场会议'}}})
  expect(calls('transfer_apply')).toHaveLength(0)
  expect(disabled('确认续写 1 项')).toBe(true)
  fireEvent.click(screen.getByLabelText(/已核对基准和目标/))
  await act(async()=>{click('确认续写 1 项')})
  expect(calls('transfer_apply')[0]?.[1]).toMatchObject({confirmed:true,previewId:'proof',guard:{expectedRevision:1,spaceId:'s'}})
  expect(await screen.findByText('V3.txt')).toBeTruthy()
  expect(screen.getByText(/续写自/).textContent).toContain('V2.txt')
  expect(document.querySelector('.version-timeline')?.textContent).toMatch(/核对会签页.*现场会议/)
  expect(screen.getByText('定稿 · f1 / V2.txt')).toBeTruthy()
  expect(calls('versions_edit')).toHaveLength(0)
})

it('已完成续写没有普通撤销，快捷键略过；中断只重新预演原批次',async()=>{
  const {flags}=await setup()
  await act(async()=>{fireEvent.click(screen.getByTitle('文件操作记录'))})
  expect(screen.getByText(/续写新版本/)).toBeTruthy()
  expect(screen.queryByText('预演撤销')).toBeNull()
  click('取消文件操作')
  await act(async()=>{fireEvent.keyDown(window,{key:'z',...(/Mac/i.test(navigator.platform)?{metaKey:true}:{ctrlKey:true})})})
  expect(calls('transfer_preview')).toHaveLength(0)
  flags.pending=true
  await act(async()=>{click('刷新记录')})
  await act(async()=>{click('预演继续')})
  expect(calls('transfer_preview')[0]?.[1]).toMatchObject({query:{action:'resume',batchId:'batch'}})
  expect(disabled('确认完成续写 1 项')).toBe(true)
})

it.each([['organize','hub'],['readOnly','hub'],['manage','project'],['manage','conflict']] as const)(
  '%s / %s 不出现真实另存入口',async(mode,kind)=>{
    const {open}=await setup(mode,kind)
    await open()
    expect(screen.queryByText('续写新版本')).toBeNull()
    expect(calls('transfer_preview')).toHaveLength(0)
  })

it.each(['flag','source','path'])('预演拒绝不匹配的续写凭据 %s',async bad=>{
  const {open,flags}=await setup()
  flags.bad=bad
  await open()
  await preview()
  expect(screen.getByText(/文件、授权或版本组已变化/)).toBeTruthy()
  expect(screen.queryByText('确认续写 1 项')).toBeNull()
  expect(screen.getByDisplayValue('现场会议')).toBeTruthy()
  expect(calls('transfer_apply')).toHaveLength(0)
})

it('修改基准或理由立即清掉确认，原扩展名、目录和字符上限都须核实，取消不写',async()=>{
  const {open}=await setup()
  await open()
  await preview()
  fireEvent.click(screen.getByLabelText(/已核对基准和目标/))
  change('基准版本','a')
  expect(screen.queryByText('确认续写 1 项')).toBeNull()
  for(const value of ['V3.pdf','../V3.txt','NUL.txt','V3','V3.txt.']) {
    change('新文件名',value)
    expect(disabled('预演续写')).toBe(true)
  }
  change('新文件名','V3.TXT')
  change('相对目录','../错误')
  expect(disabled('预演续写')).toBe(true)
  change('相对目录','')
  change('意见来源','字'.repeat(257))
  expect(disabled('预演续写')).toBe(true)
  change('意见来源','')
  for(const value of ['   ','字'.repeat(513),'字\u0007']) {
    change('修改理由',value)
    expect(disabled('预演续写')).toBe(true)
  }
  change('修改理由','😀'.repeat(512))
  expect(disabled('预演续写')).toBe(false)
  await act(async()=>{click('预演续写')})
  expect(calls('transfer_preview').at(-1)?.[1]).toMatchObject({query:{newName:'V3.TXT',sources:[{relPath:['V1.txt']}],
    destination:{folderId:'f2',relPath:[]},continuation:{baseId:'a',feedbackSource:''}}})
  expect(disabled('确认续写 1 项')).toBe(true)
  expect(screen.getByText(/基准 · /).textContent).toContain('V1.txt')
  click('返回版本组')
  expect(calls('transfer_apply')).toHaveLength(0)
})

it('同名不覆盖，改名后重新预演，过期后保留手填内容、收回位置且不自动重试',async()=>{
  const {open,flags}=await setup()
  flags.conflict='TARGET_EXISTS'
  await open()
  await preview()
  expect(disabled('确认续写 1 项')).toBe(true)
  expect(screen.getByText(/目标已有同名文件/)).toBeTruthy()
  flags.conflict=''
  change('新文件名','新稿.txt')
  await act(async()=>{click('预演续写')})
  fireEvent.click(screen.getByLabelText(/已核对基准和目标/))
  flags.fail='STALE_REVISION'
  await act(async()=>{click('确认续写 1 项')})
  expect(screen.queryByText('确认续写 1 项')).toBeNull()
  expect(screen.getByDisplayValue('核对会签页')).toBeTruthy()
  expect(screen.getByText(/请先复制需要保留的输入，再刷新工作台/)).toBeTruthy()
  expect(screen.queryByText('返回版本组')).toBeNull()
  expect(screen.getByRole('button',{name:'刷新工作台'})).toBeTruthy()
  expect(document.body.innerHTML).not.toContain('V2.txt')
  expect(calls('transfer_apply')).toHaveLength(1)
})

it('撤权时立即丢弃在途预演与文件名，保留用户输入，不再允许确认',async()=>{
  const {open}=await setup()
  await open()
  const base = send.getMockImplementation()!
  let release!:()=>void
  const pending=new Promise<void>(resolve=>{release=resolve})
  send.mockImplementation(async(cmd,args)=>{
    if(cmd==='hub_transfer_preview') await pending
    return base(cmd,args)
  })
  await preview()
  await act(async()=>{window.dispatchEvent(new Event('folderweave-hub-roots-changed'));release()})
  expect(screen.getByDisplayValue('核对会签页')).toBeTruthy()
  expect(document.body.innerHTML).not.toContain('V2.txt')
  expect(screen.queryByText('确认续写 1 项')).toBeNull()
  expect(calls('transfer_apply')).toHaveLength(0)
})

it('另存后登记中断直接打开原批次，继续时不重新提交复制或单独登记',async()=>{
  const {open,flags}=await setup()
  await open()
  await preview()
  flags.pending=true
  flags.fail='TRANSFER_PENDING'
  fireEvent.click(screen.getByLabelText(/已核对基准和目标/))
  await act(async()=>{click('确认续写 1 项')})
  expect(screen.getByText(/请从文件操作记录继续原批次/)).toBeTruthy()
  expect(screen.queryByText('确认续写 1 项')).toBeNull()
  await act(async()=>{click('打开文件操作记录')})
  await act(async()=>{click('预演继续')})
  expect(calls('transfer_preview')).toHaveLength(2)
  expect(calls('transfer_preview')[1]?.[1]).toMatchObject({query:{action:'resume',batchId:'batch'}})
  expect(screen.getByText(/副本已写入，待登记/)).toBeTruthy()
  flags.fail=''
  fireEvent.click(screen.getByLabelText(/我已了解 APFS/))
  await act(async()=>{click('确认完成续写 1 项')})
  expect(calls('transfer_apply')).toHaveLength(2)
  expect(calls('versions_edit')).toHaveLength(0)
})

it('真实撤销略过刚完成的续写，仍使用下一条可撤销记录',async()=>{
  await setup()
  const base=send.getMockImplementation()!
  send.mockImplementation(async(cmd,args)=>{
    const result=await base(cmd,args)
    if(cmd==='hub_transfer_history') return [...result as object[],{batchId:'prior',count:1,createdAt:1,action:'move',status:'completed',reverse:false}]
    return result
  })
  await act(async()=>{fireEvent.keyDown(window,{key:'z',...(/Mac/i.test(navigator.platform)?{metaKey:true}:{ctrlKey:true})})})
  expect(calls('transfer_preview')[0]?.[1]).toMatchObject({query:{action:'undo',batchId:'prior'}})
})

it('手动隐藏原定稿后只允许选择其他可见成员，隐藏扩展名后不提供续写',async()=>{
  const {open}=await setup('manage','hidden')
  await open()
  click('续写新版本')
  expect((screen.getByLabelText('基准版本') as HTMLSelectElement).value).toBe('a')
  expect(document.body.innerHTML).not.toContain('V2.txt')
  cleanup()
  const fallback=await setup('manage','hidden-all')
  await fallback.open()
  expect(screen.queryByText('续写新版本')).toBeNull()
})

async function interrupted(issue='VERSION_NAME_CONFLICT', destination=true) {
  const {flags}=await setup()
  flags.pending=true
  const base=send.getMockImplementation()!
  const current={problem:issue, invalid:'', regrant:false}
  send.mockImplementation(async (cmd,args)=>{
    if(cmd==='hub_transfer_history') return [{batchId:'batch',count:1,createdAt:10,action:'copy',reverse:false,
      continuation:true,status:'pending',...(destination?{continuationDestination:output}:{})}]
    if(cmd!=='hub_transfer_preview')return base(cmd,args)
    const {query}=args as {query:{newName?:string}}
    if(current.problem && !['TARGET_EXISTS','published'].includes(current.problem)) throw {code:current.problem}
    const name = current.invalid==='name'?'伪造.txt':query.newName??'V3.txt'
    const target = {...output,folderId:current.invalid==='root'?'f1':'f2',relPath:[current.invalid==='folder'?'错位':'归档',name]}
    const item={source:current.invalid==='base'?{...source,relPath:['替换.txt']}:source,destination:target,name,
      size:10,crossVolume:true,completed:current.problem==='published'||current.invalid==='published',conflict:current.problem==='TARGET_EXISTS'?'TARGET_EXISTS':null}
    return {action:'resume',operation:'copy',batchId:current.invalid==='batch'?'other':'batch',continuation:true,
      previewId:query.newName?'new-proof':'proof',reverse:false,canApply:!item.conflict,items:[item],
      rebindings:current.regrant && current.invalid!=='grant'?[{projectId:'p',previousFolderId:'old-root',folderId:'f2'}]:[]}
  })
  const open=async()=>{
    await act(async()=>{fireEvent.click(screen.getByTitle('文件操作记录'))})
    await act(async()=>{click('预演继续')})
  }
  return {current,open}
}

it.each(['TARGET_EXISTS','VERSION_NAME_CONFLICT'])('待登记续写 %s 允许改新名，确认只续做同一批次，编辑先清掉已勾选的同意',async issue=>{
  const {open,current}=await interrupted(issue)
  current.regrant=true
  await open()
  expect(screen.getByText(/原定目标/).textContent).toContain('归档/V3.txt')
  for(const name of ['V3.txt','新稿.pdf','../新稿.txt','']) {
    change('新文件名',name)
    expect(disabled('重新预演续写')).toBe(true)
  }
  change('新文件名','新稿.txt')
  current.problem=''
  await act(async()=>{click('重新预演续写')})
  expect(calls('transfer_preview')[1]?.[1]).toEqual({version:1,session:'session',
    query:{spaceId:'s',expectedRevision:1,action:'resume',batchId:'batch',newName:'新稿.txt'}})
  expect(disabled('确认完成续写 1 项')).toBe(true)
  fireEvent.click(screen.getByLabelText(/我已了解 APFS/))
  expect(disabled('确认完成续写 1 项')).toBe(true)
  fireEvent.click(screen.getByLabelText(/同意使用重新授权的目录/))
  expect(disabled('确认完成续写 1 项')).toBe(false)
  change('新文件名','再次修改.txt')
  expect(screen.queryByText('确认完成续写 1 项')).toBeNull()
  await act(async()=>{click('重新预演续写')})
  expect(disabled('确认完成续写 1 项')).toBe(true)
  fireEvent.click(screen.getByLabelText(/我已了解 APFS/))
  fireEvent.click(screen.getByLabelText(/同意使用重新授权的目录/))
  await act(async()=>{click('确认完成续写 1 项')})
  expect(calls('transfer_apply')).toHaveLength(1)
  expect(calls('transfer_apply')[0]?.[1]).toMatchObject({previewId:'new-proof',guard:{expectedRevision:1,spaceId:'s'}})
})

it.each(['root','folder','name','batch','published','base','grant'])('续做改名预演拒绝错位回执 %s',async invalid=>{
  const {open,current}=await interrupted('TARGET_EXISTS')
  current.regrant=true
  await open()
  current.problem=''
  current.invalid=invalid
  change('新文件名','新稿.txt')
  await act(async()=>{click('重新预演续写')})
  expect(screen.getByText(/无法核对预演内容/)).toBeTruthy()
  expect(screen.queryByText('确认完成续写 1 项')).toBeNull()
  expect(screen.getByDisplayValue('新稿.txt')).toBeTruthy()
  expect(calls('transfer_apply')).toHaveLength(0)
})

it.each(['published','VERSION_NAME_CONFLICT','TARGET_EXISTS'])('未获目标凭据或已发布不提供改名 %s',async issue=>{
  const {open}=await interrupted(issue,issue==='published')
  await open()
  expect(screen.queryByLabelText('新文件名')).toBeNull()
  expect(calls('transfer_apply')).toHaveLength(0)
})

it.each(['VERSION_NAME_CONFLICT','CATALOG_LIMIT'])('首次预演 %s 提供明确反馈并保留原因',async issue=>{
  const {open}=await setup()
  await open()
  const base=send.getMockImplementation()!
  send.mockImplementation(async(cmd,args)=>{
    if(cmd==='hub_transfer_preview')throw {code:issue}
    return base(cmd,args)
  })
  await preview()
  expect(screen.getByText(issue==='CATALOG_LIMIT'?/目录内容超出扫描上限/:/名称已有历史记录/)).toBeTruthy()
  expect(screen.getByDisplayValue('核对会签页')).toBeTruthy()
  if(issue==='VERSION_NAME_CONFLICT') {
    change('新文件名','改名.txt')
    expect(disabled('预演续写')).toBe(false)
  }
  expect(calls('transfer_apply')).toHaveLength(0)
})

it('继续预演超过目录上限，明确提示且不展示改名',async()=>{
  const {open}=await interrupted('CATALOG_LIMIT')
  await open()
  expect(screen.getByText(/目录内容超出扫描上限/)).toBeTruthy()
  expect(screen.queryByLabelText('新文件名')).toBeNull()
})

it('暂存副本改名时撤权，旧回复不能复活路径和确认选项，保留用户手填名称',async()=>{
  const {open,current}=await interrupted('TARGET_EXISTS')
  await open()
  current.problem=''
  const base=send.getMockImplementation()!
  let release!:()=>void
  const pending=new Promise<void>(done=>{release=done})
  send.mockImplementation(async(cmd,args)=>{
    if(cmd==='hub_transfer_preview') await pending
    return base(cmd,args)
  })
  change('新文件名','重试.txt')
  await act(async()=>{click('重新预演续写')})
  await act(async()=>{window.dispatchEvent(new Event('folderweave-hub-roots-changed'));release()})
  const panel = document.querySelector('.hub-transfer')!
  expect(panel.innerHTML).not.toMatch(/归档|V2.txt|V3.txt|恢复该批次/)
  expect(screen.getByDisplayValue('重试.txt')).toBeTruthy()
  expect(disabled('重新预演续写')).toBe(true)
  expect(calls('transfer_apply')).toHaveLength(0)
})

it('新名称仍占用历史编号时允许再改；复核上限明确告知且不执行',async()=>{
  const {open,current}=await interrupted('TARGET_EXISTS')
  await open()
  current.problem='VERSION_NAME_CONFLICT'
  change('新文件名','已用过.txt')
  await act(async()=>{click('重新预演续写')})
  expect(screen.getByText(/名称已有历史记录/)).toBeTruthy()
  current.problem='CATALOG_LIMIT'
  change('新文件名','尚未启用.txt')
  await act(async()=>{click('重新预演续写')})
  expect(screen.getByText(/目录内容超出扫描上限/)).toBeTruthy()
  expect(screen.getByDisplayValue('尚未启用.txt')).toBeTruthy()
  expect(screen.queryByText('确认完成续写 1 项')).toBeNull()
  expect(calls('transfer_apply')).toHaveLength(0)
})

it('核对副本后确认遇目录上限，不误报登记成功或自动重试',async()=>{
  const {open,flags}=await setup()
  await open()
  await preview()
  flags.fail='CATALOG_LIMIT'
  fireEvent.click(screen.getByLabelText(/已核对基准和目标/))
  await act(async()=>{click('确认续写 1 项')})
  expect(screen.getByText(/目录内容超出扫描上限/)).toBeTruthy()
  expect(screen.queryByText('确认续写 1 项')).toBeNull()
  expect(calls('transfer_apply')).toHaveLength(1)
})
