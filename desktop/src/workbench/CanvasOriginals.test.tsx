// @vitest-environment jsdom
import { act, cleanup, fireEvent, screen, waitFor } from '@testing-library/react'
import { afterEach, expect, it, vi } from 'vitest'
import { fixture, send, change, click } from './canvasFixture'

vi.mock('@tauri-apps/api/core', () => ({ invoke: vi.fn() }))
afterEach(() => {cleanup(); send.mockReset()})
const calls = (cmd:string) => send.mock.calls.filter(([c]) => c === 'hub_'+cmd)
const disabled = (name:string) => (screen.getByRole('button',{name}) as HTMLButtonElement).disabled
const name = '合同.txt'
const source = {projectId:'p',folderId:'f1',relPath:[name]}
const trash = {mode:'managed',original:source,retentionDays:30,size:10,trashedAtMs:1700000000000}
const impact = {references:2,links:3,todos:4,versionGroups:1}
const menu = (file:HTMLElement, label:RegExp) => {
  fireEvent.contextMenu(file)
  fireEvent.click(screen.getByRole('menuitem',{name:label}))
}
async function setup(mode:'manage'|'organize'|'readOnly'='manage') {
  const {mount,controls} = fixture()
  const base = send.getMockImplementation()!
  const flags = {fail:'',error:'',conflict:'',replacement:false,bad:'',history:'trash',initialize:true}
  send.mockImplementation(async (cmd,args) => {
    const {query,folderId,relPath} = args as {folderId:string;relPath:string[];query:{
      selector:{by:string;relPath:string[]};action:string;newName?:string;destination?:{relPath:string[]};retentionDays?:number}}
    if (cmd === 'hub_target_resolve') {
      const result = await base(cmd,args) as object
      return {...result,...flags.replacement?{stableId:'replacement'}:{},...(query.selector.relPath?{relPath:query.selector.relPath}:{})}
    }
    if (cmd === 'hub_project_file_preview') return {folderId,relPath,name,kind:'text',text:'原件正文',sizeBytes:10,
      ext:'txt',warnings:[],pages:[],rows:[],archiveEntries:[]}
    if (cmd === 'hub_transfer_history') return [
      {batchId:'x',createdAt:1,status:'completed',count:1,action:flags.history,reverse:false,...flags.history==='trash'?{trash}:{}},
      {batchId:'y',createdAt:2,status:'undone',count:1,action:'trash',reverse:true,trash},
    ]
    if (cmd === 'hub_transfer_preview') {
      if (flags.fail) throw {code:flags.fail,message:'/private/secret'}
      const action = query.action
      const operation = ['undo','redo','resume'].includes(action) ? flags.history : action
      const reverse = action==='undo'
      const isRename = operation==='rename'
      const final = flags.bad==='restore'?'错误位置.txt':query.newName ?? (isRename?'新合同.txt':name)
      const destination = {...source,relPath:[...(query.destination?.relPath ?? []),final]}
      return {action,operation,reverse,previewId:'proof',batchId:'x',canApply:!flags.conflict,rebindings:[],
        requiresApfsAck:isRename,requiresSnapshot:isRename&&!reverse,initializePrivateProject:isRename&&!reverse&&flags.initialize,
        impact:flags.bad==='impact'?undefined:impact,trash:isRename?undefined:{...trash,retentionDays:query.retentionDays??30,
          trashedAtMs:action==='trash'?null:trash.trashedAtMs},
        items:[{source:flags.bad==='target'?{...source,folderId:'f2'}:isRename?source:destination,destination,name:final,
          size:10,completed:false,crossVolume:false,conflict:flags.conflict||null}]}
    }
    if (cmd === 'hub_transfer_apply') {
      if (flags.error) throw {code:flags.error,message:'/private/secret'}
      return {...await base('hub_state_read',{}) as object,revision:2}
    }
    return base(cmd,args)
  })
  const [a,b] = await mount(mode)
  return {a:a!,b:b!,flags,controls}
}
async function rename(a:HTMLElement) {
  await act(async () => {fireEvent.keyDown(a,{key:'F2'})})
  change('新文件名','新合同.txt')
  await act(async () => { click('预演改名') })
}

it('F2 先核实一件原件，改名须展示影响、保护快照，并分别确认 APFS 和本机私有建档', async () => {
  const {a} = await setup()
  await rename(a)
  expect(calls('transfer_preview')[0]?.[1]).toMatchObject({query:{spaceId:'s',expectedRevision:1,action:'rename',
    sources:[{...source,catalogRevision:'c1'}],newName:'新合同.txt'}})
  expect(document.querySelector('.hub-transfer')?.textContent).toMatch(/引用 2.*关系 3.*待办 4.*版本组 1/)
  expect(screen.getByText(/执行前将创建保护快照/)).toBeTruthy()
  expect(calls('transfer_apply')).toHaveLength(0)
  fireEvent.click(screen.getByLabelText(/我已了解 APFS/))
  expect(disabled('确认改名 1 项')).toBe(true)
  fireEvent.click(screen.getByLabelText(/同意.*本机私有/))
  await act(async () => {click('确认改名 1 项')})
  expect(calls('transfer_apply')).toHaveLength(1)
  expect(calls('transfer_apply')[0]?.[1]).toMatchObject({confirmed:true,apfsAcknowledged:true,initializePrivateProject:true,
    previewId:'proof',guard:{spaceId:'s',expectedRevision:1}})
})

it('右键回收先预演同卷托管位置，期限 1 到 3650 天，取消无写入', async () => {
  const {a} = await setup()
  menu(a,/^移入回收站/)
  const days = await screen.findByLabelText('保留天数')
  await waitFor(() => expect((days as HTMLInputElement).disabled).toBe(false))
  expect((days as HTMLInputElement).value).toBe('30')
  for(const n of ['0','3651','1.2']) {
    change('保留天数',n)
    expect(disabled('预演回收')).toBe(true)
  }
  change('保留天数','90')
  await act(async () => {click('预演回收')})
  expect(calls('transfer_preview')[0]?.[1]).toMatchObject({query:{action:'trash',retentionDays:90,sources:[{...source,catalogRevision:'c1'}]}})
  expect(document.querySelector('.hub-transfer')?.textContent).toMatch(/同卷托管回收站/)
  expect(screen.getByText(/仅提醒/)).toBeTruthy()
  click('取消文件操作')
  expect(calls('transfer_apply')).toHaveLength(0)
  expect(calls('project_item_trash')).toHaveLength(0)
})

it('从磁盘历史只列仍在回收站的原件，同名时指定同根目录并另存再确认', async () => {
  const {flags} = await setup()
  flags.conflict = 'TARGET_EXISTS'
  await act(async () => {fireEvent.click(screen.getByTitle('文件操作记录'))})
  click('回收站')
  expect(screen.getAllByText('预演恢复')).toHaveLength(1)
  await act(async () => {click('预演恢复')})
  expect(disabled('确认恢复 1 项')).toBe(true)
  const content = document.querySelector('.hub-transfer')?.textContent
  expect(content).toContain('恢复文件 · 1')
  expect(content).toContain('单个普通文件')
  expect(content).not.toMatch(/1–100|移入回收站|回收期间/)
  flags.conflict = ''
  change('恢复文件名','保留合同.txt')
  change('恢复到','other')
  change('相对目录','归档/合同')
  expect(screen.queryByText('确认恢复 1 项')).toBeNull()
  await act(async () => {click('重新预演恢复')})
  expect(calls('transfer_preview').at(-1)?.[1]).toMatchObject({query:{action:'undo',batchId:'x',newName:'保留合同.txt',
    destination:{projectId:'p',folderId:'f1',relPath:['归档','合同'],catalogRevision:'c1'}}})
  expect(document.querySelector('.hub-transfer')?.textContent).toContain('f1/归档/合同/保留合同.txt')
  await act(async () => {click('确认恢复 1 项')})
  expect(calls('transfer_apply')).toHaveLength(1)
})

it('临时显示和恢复过滤只重新读取目录，不修改偏好或原件', async () => {
  await setup()
  fireEvent.click(screen.getByTitle('显示已隐藏的文件'))
  expect(screen.getByText(/CAD.*\.bak/)).toBeTruthy()
  expect(screen.getByText(/Office.*\.tmp/)).toBeTruthy()
  await act(async () => { click('恢复过滤') })
  expect(screen.queryByText('恢复过滤')).toBeNull()
  expect(calls('prefs_save')).toHaveLength(0)
  expect(calls('transfer_apply')).toHaveLength(0)
})

it.each(['organize','readOnly'] as const)('%s 与文件夹、多选均不能改名或回收', async mode => {
  const {a} = await setup(mode)
  fireEvent.keyDown(a,{key:'F2'})
  fireEvent.keyDown(a,{key:'Backspace',metaKey:true})
  expect(document.querySelector('.hub-transfer')).toBeNull()
  expect(calls('transfer_preview')).toHaveLength(0)
  expect(calls('transfer_apply')).toHaveLength(0)
})

it('仅单件普通文件能执行，目录与批量不走旧路径直写', async () => {
  const {a,b} = await setup()
  const folder = document.querySelector<HTMLElement>('[data-canvas-node-key="folder:f1"]')!
  fireEvent.contextMenu(folder)
  for (const name of [/^重命名/,/^移入回收站/]) expect((screen.getByRole('menuitem',{name}) as HTMLButtonElement).disabled).toBe(true)
  fireEvent.keyDown(window,{key:'Escape'})
  fireEvent.click(a,{metaKey:true})
  fireEvent.click(b,{metaKey:true})
  expect(disabled('移入回收站')).toBe(true)
  fireEvent.keyDown(a,{key:'F2'})
  fireEvent.keyDown(window,{key:'Backspace',metaKey:true})
  expect(document.querySelector('.hub-transfer')).toBeNull()
  expect(calls('project_item_trash')).toHaveLength(0)
})

it.each(['rename','trash'])('预览后同名替换，%s 必须核验原 ID，不能按原路径降级', async action => {
  const {a,flags} = await setup()
  fireEvent.click(a)
  await screen.findByText('原件正文')
  flags.replacement = true
  menu(a,action==='rename'?/^重命名/:/^移入回收站/)
  await screen.findByText(/文件或工作台已变化/)
  expect(calls('target_resolve').at(-1)?.[1]).toMatchObject({query:{selector:{by:'record',stableId:'obj-f1'}}})
  expect(document.querySelector('.hub-transfer')?.textContent).not.toContain(name)
  expect(calls('transfer_preview')).toHaveLength(0)
  expect(calls('transfer_apply')).toHaveLength(0)
})

it('预览没有身份证明时禁止再次按位置核实改名', async () => {
  const {a,controls} = await setup()
  controls.resolveError = 'AMBIGUOUS'
  fireEvent.click(a)
  await screen.findByText('原件正文')
  controls.resolveError = ''
  await act(async () => {fireEvent.keyDown(a,{key:'F2'})})
  expect(screen.getByText(/无法唯一核实/)).toBeTruthy()
  expect(calls('target_resolve')).toHaveLength(1)
  expect(calls('transfer_preview')).toHaveLength(0)
})

it.each(['ACCESS_DENIED','VOLUME_OFFLINE','STALE_REVISION','RESCAN_REQUIRED'])('%s 拒绝预演后只留手填名称，不泄露路径或发送确认', async fail => {
  const {a,flags} = await setup()
  flags.fail = fail
  await rename(a)
  expect(document.querySelector('.hub-transfer [role=alert]')).toBeTruthy()
  expect(document.querySelector('.hub-transfer')?.textContent).not.toMatch(/private|secret|f1\//)
  expect(screen.getByDisplayValue('新合同.txt')).toBeTruthy()
  expect(disabled('预演改名')).toBe(true)
  expect(calls('transfer_apply')).toHaveLength(0)
})

it.each(['target','impact'])('预演 %s 不可核实拒绝确认', async bad => {
  const {a,flags} = await setup()
  flags.bad = bad
  await rename(a)
  expect(screen.getByText(/无法核对预演内容/)).toBeTruthy()
  expect(screen.queryByText('确认改名 1 项')).toBeNull()
  expect(calls('transfer_apply')).toHaveLength(0)
})

it('改名不接受保留名或原名，重新编辑清除确认，确认过期只发送一次', async () => {
  const {a,flags} = await setup()
  await act(async () => {fireEvent.keyDown(a,{key:'F2'})})
  for (const value of ['合同.txt','NUL.txt','CONIN$.txt','../文件','A.','LPT¹.docx',' .tmp','图'.repeat(86)]) {
    change('新文件名',value)
    expect(disabled('预演改名')).toBe(true)
  }
  change('新文件名','改名.txt')
  await act(async () => {click('预演改名')})
  fireEvent.click(screen.getByLabelText(/我已了解 APFS/))
  fireEvent.click(screen.getByLabelText(/同意.*本机私有/))
  change('新文件名','最终.txt')
  expect(screen.queryByText('确认改名 1 项')).toBeNull()
  flags.initialize = false
  await act(async () => {click('预演改名')})
  expect(disabled('确认改名 1 项')).toBe(true)
  expect(screen.queryByLabelText(/同意.*本机私有/)).toBeNull()
  flags.error = 'STALE_REVISION'
  fireEvent.click(screen.getByLabelText(/我已了解 APFS/))
  await act(async () => {click('确认改名 1 项')})
  expect(screen.getByText(/文件或工作台已变化/)).toBeTruthy()
  expect(calls('transfer_apply')).toHaveLength(1)
  expect(calls('transfer_apply')[0]?.[1]).not.toHaveProperty('initializePrivateProject')
  expect(screen.queryByText('确认改名 1 项')).toBeNull()
})

it('回收快捷键不接收组合输入，确认只走受保护批次', async () => {
  const {a} = await setup()
  fireEvent.keyDown(a,{key:'Backspace',metaKey:true,isComposing:true})
  expect(calls('target_resolve')).toHaveLength(0)
  await act(async () => {fireEvent.keyDown(a,{key:'Backspace',metaKey:true})})
  await act(async () => {click('预演回收')})
  await act(async () => {click('确认移入回收站 1 项')})
  expect(calls('transfer_apply')).toHaveLength(1)
  expect(calls('transfer_apply')[0]?.[1]).not.toHaveProperty('apfsAcknowledged')
  expect(calls('project_item_trash')).toHaveLength(0)
})

it('在途改名预演发生撤权，迟到响应不复活原件，保留用户输入', async () => {
  const {a} = await setup()
  const original = send.getMockImplementation()!
  let finish!:()=>void
  const pending = new Promise<void>(r=>{finish=r})
  send.mockImplementation(async (cmd,args)=>{
    if (cmd==='hub_transfer_preview') await pending
    return original(cmd,args)
  })
  await rename(a)
  await act(async () => {window.dispatchEvent(new Event('folderweave-hub-roots-changed')); finish()})
  expect(screen.getByDisplayValue('新合同.txt')).toBeTruthy()
  expect(document.querySelector('.hub-transfer')?.textContent).not.toContain('f1/')
  expect(screen.queryByText('确认改名 1 项')).toBeNull()
  expect(calls('transfer_apply')).toHaveLength(0)
})

it('恢复预演不可擅自改变未指定的文件名或目录', async () => {
  const {flags} = await setup()
  flags.bad = 'restore'
  await act(async () => {fireEvent.click(screen.getByTitle('文件操作记录'))})
  click('回收站')
  await act(async () => {click('预演恢复')})
  expect(screen.getByText(/无法核对预演内容/)).toBeTruthy()
  expect(screen.queryByText('确认恢复 1 项')).toBeNull()
})

it('全局快捷键优先核实明确选中的单项，不沿用另一目录的旧预览', async () => {
  const {a,b} = await setup()
  fireEvent.click(a)
  await screen.findByText('原件正文')
  fireEvent.click(b,{metaKey:true})
  await act(async () => {fireEvent.keyDown(window,{key:'F2'})})
  expect(calls('target_resolve').at(-1)?.[1]).toMatchObject({query:{folderId:'f2',selector:{by:'entry'}}})
})

it('恢复过滤清除临时显示时打开的文件和选区，快捷键不能再操作旧目标', async () => {
  await setup()
  await act(async () => {fireEvent.click(screen.getByTitle('显示已隐藏的文件'))})
  const first = await screen.findAllByText('合同.txt')
  fireEvent.click(first[0]!)
  await screen.findByText('原件正文')
  await act(async () => {click('恢复过滤')})
  expect(screen.queryByText('原件正文')).toBeNull()
  await act(async () => {fireEvent.keyDown(window,{key:'F2'})})
  expect(document.querySelector('.hub-transfer')).toBeNull()
})

it('无法建立保护快照时解释改名已停止，保留输入且不确认', async () => {
  const {a,flags} = await setup()
  flags.fail = 'SNAPSHOT_REQUIRED'
  await rename(a)
  expect(screen.getByText(/无法核实保护快照/)).toBeTruthy()
  expect(screen.getByDisplayValue('新合同.txt')).toBeTruthy()
  expect(calls('transfer_apply')).toHaveLength(0)
})

it('历史回收项缺少已授权原位置时保持脱敏并禁止恢复', async () => {
  await setup()
  const base = send.getMockImplementation()!
  send.mockImplementation(async (cmd,args) => cmd==='hub_transfer_history'
    ? [{batchId:'hidden',createdAt:1,status:'completed',count:1,action:'trash',reverse:false}] : base(cmd,args))
  await act(async () => {fireEvent.click(screen.getByTitle('文件操作记录'))})
  click('回收站')
  expect(screen.getByText(/原位置不可核实/)).toBeTruthy()
  expect(disabled('预演恢复')).toBe(true)
  expect(document.querySelector('.hub-transfer')?.textContent).not.toContain(name)
  expect(calls('transfer_preview')).toHaveLength(0)
})

async function restoreCase(pending: boolean, issue: string, regrant = false) {
  const {flags} = await setup()
  const original = {...source,relPath:['旧目录',name]}
  const previous = pending ? ['上次位置','另存.txt'] : original.relPath
  const initial = send.getMockImplementation()!
  const controls = {bad:'',issue}
  send.mockImplementation(async(cmd,args) => {
    if (cmd === 'hub_transfer_history') return [{batchId:'x',createdAt:1,status:pending?'pending':'completed',count:1,
      action:'trash',reverse:pending,trash:{...trash,original}}]
    if (cmd !== 'hub_transfer_preview') return initial(cmd,args)
    const {query:q} = args as {query:{newName?:string;destination?:{relPath:string[]}}}
    if (controls.issue === 'lost') throw {code:'RESTORE_PARENT_UNAVAILABLE'}
    const result = await initial(cmd,args) as Record<string,unknown>
    const parent = controls.bad === 'parent' ? ['错位'] : q.destination?.relPath ?? previous.slice(0,-1)
    const dest = {...source,relPath:[...parent,q.newName ?? previous.at(-1)!]}
    const blocked = controls.issue === 'conflict'
    return {...result,reverse:true,canApply:!blocked,
      trash:{...trash,original:controls.bad==='origin'?source:original},
      rebindings:regrant?[{projectId:controls.bad==='project'?'alien':'p',previousFolderId:'f-old',folderId:'f1'}]:[],
      items:[{source:dest,destination:dest,name:dest.relPath.at(-1),size:10,crossVolume:false,
        completed:controls.issue==='published',conflict:blocked?'TARGET_EXISTS':null}]}
  })
  const open = async () => {
    await act(async()=>{fireEvent.click(screen.getByTitle('文件操作记录'))})
    await act(async()=>{click(pending?'预演继续':'预演恢复')})
  }
  return {controls,flags,open}
}

it.each([false,true])('原父目录失联，pending=%s 保留同根改向，必须显式选择已核实的目录', async pending => {
  const {controls,open} = await restoreCase(pending,'lost')
  await open()
  expect(screen.getByText(/恢复目录已移动或不可用/)).toBeTruthy()
  expect(disabled('重新预演恢复')).toBe(true)
  change('恢复文件名','恢复.txt')
  expect(disabled('重新预演恢复')).toBe(true)
  change('恢复到','root')
  controls.issue = ''
  await act(async()=>{click('重新预演恢复')})
  expect(calls('transfer_preview').at(-1)?.[1]).toMatchObject({query:{action:pending?'resume':'undo',batchId:'x',
    destination:{projectId:'p',folderId:'f1',relPath:[],catalogRevision:'c1'},newName:'恢复.txt'}})
  expect(disabled(pending?'确认继续恢复 1 项':'确认恢复 1 项')).toBe(false)
  expect(calls('transfer_apply')).toHaveLength(0)
})

it('中断恢复发生晚到重名，核对上次请求后可按 resume 改向同根目录', async()=>{
  const {controls,open} = await restoreCase(true,'conflict')
  await open()
  expect(document.querySelector('.hub-transfer')?.textContent).toContain('上次位置/另存.txt')
  expect(disabled('确认继续恢复 1 项')).toBe(true)
  change('恢复到','other')
  change('相对目录','项目/合同')
  change('恢复文件名','修改.txt')
  controls.issue = ''
  await act(async()=>{click('重新预演恢复')})
  expect(calls('transfer_preview').at(-1)?.[1]).toMatchObject({query:{action:'resume',batchId:'x',
    destination:{projectId:'p',folderId:'f1',relPath:['项目','合同'],catalogRevision:'c1'},newName:'修改.txt'}})
  expect(disabled('确认继续恢复 1 项')).toBe(false)
  await act(async()=>{click('确认继续恢复 1 项')})
  expect(calls('transfer_apply')).toHaveLength(1)
})

it('恢复已在其他位置发布时只允许继续，不能另存', async()=>{
  const {open} = await restoreCase(true,'published')
  await open()
  expect(document.querySelector('.hub-transfer')?.textContent).toContain('上次位置/另存.txt')
  expect(screen.queryByLabelText('恢复文件名')).toBeNull()
  expect(disabled('确认继续恢复 1 项')).toBe(false)
})

it.each([false,true])('同项目重授可恢复，pending=%s 必须重新同意并在编辑时清空',async pending=>{
  const {open} = await restoreCase(pending,'',true)
  await open()
  const confirm = pending?'确认继续恢复 1 项':'确认恢复 1 项'
  expect(disabled(confirm)).toBe(true)
  fireEvent.click(screen.getByLabelText(/同意使用重新授权的目录/))
  expect(disabled(confirm)).toBe(false)
  if(!pending) {
    change('恢复文件名','新文件.txt')
    await act(async()=>{click('重新预演恢复')})
    expect(disabled(confirm)).toBe(true)
  }
  expect(calls('transfer_apply')).toHaveLength(0)
})

it.each(['origin','project'])('重授后核对原件、项目，不接受错误 %s',async bad=>{
  const {open,controls} = await restoreCase(true,'',true)
  controls.bad = bad
  await open()
  expect(screen.getByText(/无法核对预演内容/)).toBeTruthy()
  expect(screen.queryByText('确认继续恢复 1 项')).toBeNull()
})

it.each(['详细列表','缩略图'])('%s 在子目录按 ⌘⌫ 取消回收后停留，单独退格才返回',async mode=>{
  const {mount} = fixture()
  const base = send.getMockImplementation()!
  send.mockImplementation(async(cmd,args)=>{
    const {relPath,query} = args as {relPath:string[];query:{selector:{relPath:string[]}}}
    const reply = await base(cmd,args) as Record<string,unknown>
    if(cmd==='hub_target_resolve') return {...reply,relPath:query.selector.relPath}
    if(cmd!=='hub_project_folder_entries') return reply
    const child = relPath.length ? '子项.txt' : '归档'
    const entry = {name:child,kind:relPath.length?'file':'folder',relPath:[...relPath,child],sizeBytes:5,childCount:1,ext:''}
    return {...reply,relPath,entries:relPath.length?[entry]:[entry,...reply.entries as object[]]}
  })
  await mount('manage')
  fireEvent.click(screen.getByTitle(mode))
  fireEvent.doubleClick(await screen.findByTitle('归档'))
  const item = (await screen.findByTitle('子项.txt')).closest('button,tr')!
  await act(async()=>{fireEvent.keyDown(item,{key:'Backspace',metaKey:true})})
  expect(screen.getByLabelText('保留天数')).toBeTruthy()
  click('取消文件操作')
  expect(screen.getByTitle('子项.txt')).toBeTruthy()
  fireEvent.keyDown(window,{key:'Backspace'})
  expect(screen.queryByTitle('子项.txt')).toBeNull()
  expect(screen.getByTitle('归档')).toBeTruthy()
})

it('中断恢复只改名时也必须核对未改动的上次目录',async()=>{
  const {open,controls} = await restoreCase(true,'conflict')
  await open()
  change('恢复文件名','同目录.txt')
  controls.bad='parent'
  controls.issue=''
  await act(async()=>{click('重新预演恢复')})
  const query = calls('transfer_preview').at(-1)?.[1] as {query:object}
  expect(query.query).toMatchObject({action:'resume',newName:'同目录.txt'})
  expect(query.query).not.toHaveProperty('destination')
  expect(screen.getByText(/无法核对预演内容/)).toBeTruthy()
  expect(screen.queryByText('确认继续恢复 1 项')).toBeNull()
})

it('中断恢复改向期间撤权立即撤下原位置、上次指定的位置和重授确认',async()=>{
  const {open} = await restoreCase(true,'conflict',true)
  await open()
  change('恢复文件名','用户填入的名称.txt')
  await act(async()=>{window.dispatchEvent(new Event('folderweave-hub-roots-changed'))})
  expect(screen.getByDisplayValue('用户填入的名称.txt')).toBeTruthy()
  const panel = document.querySelector('.hub-transfer')!
  expect(panel.innerHTML).not.toMatch(/上次位置|另存\.txt|旧目录|f-old|合同\.txt/)
  expect(disabled('重新预演恢复')).toBe(true)
  expect(calls('transfer_apply')).toHaveLength(0)
})
