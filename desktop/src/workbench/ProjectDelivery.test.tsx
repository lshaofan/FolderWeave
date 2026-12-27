// @vitest-environment jsdom
import { act, cleanup, fireEvent, screen, waitFor, within } from '@testing-library/react'
import { afterEach, expect, it, vi } from 'vitest'
import { change, click, fixture, send } from './canvasFixture'

vi.mock('@tauri-apps/api/core', () => ({ invoke: vi.fn() }))
afterEach(() => { cleanup(); send.mockReset() })
const calls = (name:string) => send.mock.calls.filter(([cmd])=>cmd==='hub_delivery_'+name)
const scope = {spaceId:'s',projectId:'p'}
const target = {...scope,folderId:'f1',kind:'file',stableId:'obj-f1',relPath:['合同.txt'],catalogRevision:'c1',revision:1}
const item = {stableId:'obj-f1',folderId:'f1',relPath:['合同.txt'],outputName:'合同.txt',sha256:'a'.repeat(64),size:10,
  groupId:'group1',finalId:'obj-f1',blockedReason:null}
const summary = {deliveryId:'package1',projectId:'p',recipient:'验收组',purpose:'复核',notes:'留存',mode:'zip',outputName:'送审.zip',count:1,createdAt:1700000000000}
const hit = {hitId:'hit',kind:'delivery',id:'package1',title:'送审.zip',projectId:'p',folderId:null,relPath:null,catalogRevision:null,source:'name',excerpt:'验收组',ranges:[]}
async function setup(mode:'organize'|'readOnly'='organize') {
  const app = fixture()
  const base = send.getMockImplementation()!
  const opts = {risk:false,blocked:false,fail:'',status:'unchanged',replacement:false,malformed:false}
  send.mockImplementation(async(cmd,args) => {
    const {query:q} = args as {query:{exclude?:string[],jobId:string,expectedRevision:number}}
    if (cmd==='hub_search') return {spaceId:'s',revision:1,jobId:q.jobId,generation:'g',hits:[hit],partial:false,paused:false,truncated:false,total:1}
    if (cmd==='hub_search_resolve') return hit
    if (cmd==='hub_delivery_history') return [summary]
    if (cmd==='hub_delivery_check') return {record:summary,packageStatus:'verified',items:[{...item,status:opts.status,
      finalChanged:opts.status==='changed',target:opts.status==='unavailable'?null:{...target,revision:q.expectedRevision}}]}
    if (cmd==='hub_delivery_preview') {
      const blocked = opts.blocked && !q.exclude?.length
      return {previewId:'package1',outputName:'送审.zip',mode:'zip',canApply:!blocked,risks:opts.risk?['DOCUMENT_HISTORY']:[],
        items:[opts.malformed?{...item,stableId:'another'}:item,...blocked?[{...item,stableId:'private',relPath:null,outputName:null,
          sha256:null,size:null,groupId:null,finalId:null,blockedReason:'RESTRICTED'}]:[]]}
    }
    if (cmd==='hub_delivery_apply') {
      if (opts.fail) throw {code:opts.fail,message:'/secret/data'}
      return {...await base('hub_state_read',{}) as object,revision:2}
    }
    if (cmd==='hub_project_file_preview') return {...target,name:'合同.txt',kind:'text',text:'合同正文',warnings:[],pages:[],rows:[],archiveEntries:[],ext:'txt',sizeBytes:10}
    const result = await base(cmd,args)
    if(cmd==='hub_target_resolve' && opts.replacement) return {...result as object,stableId:'changed'}
    return result
  })
  const [file,b] = await app.mount(mode)
  return {opts,file:file!,b:b!}
}
function start(node:HTMLElement) {
  fireEvent.contextMenu(node)
  fireEvent.click(screen.getByRole('menuitem',{name:/打包交付/}))
}
async function fill() {
  const select = await screen.findByLabelText('交付目录')
  fireEvent.change(select,{target:{value:'f2'}})
  change('接收对象','验收组')
  change('用途','复核')
  change('交付包名称','送审')
  change('说明（可选）','留存')
}
const preflight = () => act(async()=>{click('预检交付')})
it('无旧身份证明的文件明确重选，预检带稳定身份，风险未确认不能生成，成功打开当次记录',async()=>{
  const {opts,file} = await setup()
  opts.risk=true
  start(file)
  await fill()
  const source = await screen.findByRole('checkbox',{name:/合同.txt/}) as HTMLInputElement
  expect(source.checked).toBe(false)
  await preflight()
  expect(calls('preview')).toHaveLength(0)
  fireEvent.click(source)
  await preflight()
  expect(calls('preview')[0]?.[1]).toMatchObject({query:{...scope,expectedRevision:1,recipient:'验收组',purpose:'复核',notes:'留存',
    mode:'zip',outputName:'送审',selection:[{...scope,folderId:'f1',kind:'file',stableId:'obj-f1',catalogRevision:'c1'}],
    destination:{...scope,folderId:'f2',kind:'folder',stableId:'dir-f2',catalogRevision:'c1'}}})
  expect(screen.getByText('SHA256SUMS.txt')).toBeTruthy()
  click('确认生成 1 项')
  expect(calls('apply')).toHaveLength(0)
  fireEvent.click(screen.getByRole('checkbox',{name:/我已核对/}))
  await act(async()=>{click('确认生成 1 项')})
  expect(calls('apply')[0]?.[1]).toMatchObject({previewId:'package1',confirmed:true,riskAcknowledged:true,
    guard:{spaceId:'s',expectedRevision:1,operationId:expect.any(String)}})
  expect(await screen.findByText('交付包校验通过')).toBeTruthy()
  expect(calls('check')[0]?.[1]).toMatchObject({query:{...scope,expectedRevision:2,deliveryId:'package1'}})
})
it('授权根按目录预检，默认阻断敏感项，原选区重演排除后再确认，变更拒绝不假成功',async()=>{
  const {opts} = await setup()
  opts.blocked=true
  start(document.querySelector('.hub-pcanvas-folder-toggle')!)
  await fill()
  await preflight()
  expect(calls('preview')[0]?.[1]).toMatchObject({query:{selection:[{kind:'folder',stableId:'dir-f1'}]}})
  expect(screen.getByText(/受限或敏感/)).toBeTruthy()
  expect(screen.queryByText(/确认生成/)).toBeNull()
  await act(async()=>{click('排除全部阻断项')})
  expect(calls('preview')[1]?.[1]).toMatchObject({query:{exclude:['private']}})
  opts.fail='STALE_REVISION'
  await act(async()=>{click('确认生成 1 项')})
  expect(screen.queryByText(/确认生成/)).toBeNull()
  expect(screen.getByDisplayValue('验收组')).toBeTruthy()
  expect(screen.queryByText(/secret/)).toBeNull()
  expect(calls('check')).toHaveLength(0)
})
it('只读可按命中打开正确记录，核对后标明当前原件已变，提供定稿组跳转',async()=>{
  const {file,opts}=await setup('readOnly')
  opts.status='changed'
  fireEvent.contextMenu(file)
  expect(screen.getByRole('menuitem',{name:/打包交付/}).hasAttribute('disabled')).toBe(true)
  fireEvent.keyDown(window,{key:'Escape'})
  fireEvent.keyDown(window,{key:'k',ctrlKey:true})
  const palette=within(screen.getByRole('dialog',{name:'命令面板'}))
  fireEvent.change(palette.getByLabelText('搜索当前空间'),{target:{value:'验收组'}})
  fireEvent.click((await palette.findAllByText('送审.zip'))[0]!)
  expect(await screen.findByText('交付后已修改')).toBeTruthy()
  expect(screen.getByRole('button',{name:'定位当前原件'})).toBeTruthy()
  expect(screen.getByRole('button',{name:'查看版本组'})).toBeTruthy()
  expect(calls('check')[0]?.[1]).toMatchObject({query:{...scope,expectedRevision:1,deliveryId:'package1'}})
})

it('工作台发布新修订先于异步返回，交付成功仍核对本次回执，唯一根不显示标识',async()=>{
  const {render}=await import('@testing-library/react')
  const {flushSync}=await import('react-dom')
  const {ProjectDelivery}=await import('./delivery/ProjectDelivery')
  const {createDefaultHubState}=await import('../bridge/hub')
  fixture()
  const state=await send('hub_state_read',{}) as ReturnType<typeof createDefaultHubState>
  const base=send.getMockImplementation()!
  send.mockImplementation(async(cmd,args)=>{
    if(cmd==='hub_delivery_preview')return {previewId:'package1',outputName:'送审.zip',mode:'zip',canApply:true,risks:[],items:[item]}
    if(cmd==='hub_delivery_check')return {record:summary,packageStatus:'verified',items:[{...item,status:'unchanged',finalChanged:false,target:{...target,revision:2}}]}
    return base(cmd,args)
  })
  const start={scope:{...scope,expectedRevision:1},epoch:0,inputs:[{kind:'folder' as const,folderId:'f1',relPath:[]}]}
  const view=(revision:number)=><ProjectDelivery state={{...state,revision}} start={start} session="session" zh epoch={0}
    busy={false} blocked={false} readOnly={false} navigate={vi.fn()} onExpired={vi.fn()} back={vi.fn()} project={state.projects[0]!}
    publish={async (_id,_ack,_guard,committed)=>{
      flushSync(()=>{
        committed()
        app.rerender(view(2))
      })
    }}/>
  const app=render(view(1))
  await fill()
  await preflight()
  await act(async()=>{click('确认生成 1 项')})
  expect(await screen.findByText('交付包校验通过')).toBeTruthy()
  expect(screen.queryByText(/#f1/)).toBeNull()
})

it('已预览文件只凭原编号重核，同名替换后没有按路径降级',async()=>{
  const {file,opts}=await setup()
  fireEvent.click(file)
  await screen.findByText('合同正文')
  opts.replacement=true
  start(file)
  expect(await screen.findByRole('alert')).toBeTruthy()
  expect(send.mock.calls.filter(([cmd])=>cmd==='hub_target_resolve').at(-1)?.[1]).toMatchObject({
    query:{folderId:'f1',selector:{by:'record',stableId:'obj-f1'}}})
  expect(screen.queryByText(/合同\.txt/)).toBeNull()
  expect(calls('preview')).toHaveLength(0)
})
it('跨根同名多选按稳定身份带入且逐件勾选，拒绝不在选区的回执',async()=>{
  const {file,b,opts}=await setup()
  opts.malformed=true
  fireEvent.click(file,{ctrlKey:true})
  fireEvent.click(b,{ctrlKey:true})
  start(file)
  await fill()
  const boxes=await screen.findAllByRole('checkbox',{name:/合同.txt/})
  expect(boxes).toHaveLength(2)
  boxes.forEach(box=>fireEvent.click(box))
  await preflight()
  expect(calls('preview')[0]?.[1]).toMatchObject({query:{selection:[
    {stableId:'obj-f1',folderId:'f1',catalogRevision:'c1'},
    {stableId:'obj-f2',folderId:'f2',catalogRevision:'c1'}]}})
  expect(screen.getByText(/无法核对交付清单/)).toBeTruthy()
  expect(screen.queryByText(/确认生成/)).toBeNull()
})
it('撤权立即撤销清单和旧确认，迟到重演不得显示来源，保留纯手填内容',async()=>{
  await setup()
  start(document.querySelector('.hub-pcanvas-folder-toggle')!)
  await fill()
  await preflight()
  const base=send.getMockImplementation()!
  let finish!:()=>void
  send.mockImplementation(async(cmd,args)=>{
    if(cmd==='hub_delivery_preview') await new Promise<void>(resolve=>{finish=resolve})
    return base(cmd,args)
  })
  click('排除')
  await act(async()=>{window.dispatchEvent(new Event('folderweave-hub-roots-changed'));finish()})
  expect(screen.getByDisplayValue('验收组')).toBeTruthy()
  expect(screen.queryByText(/合同.txt/)).toBeNull()
  expect(screen.queryByText(/确认生成/)).toBeNull()
  expect(calls('apply')).toHaveLength(0)
})
it('交付记录回跳核对当时的定稿成员，换稿后不能把本次签收标到新定稿',async()=>{
  const {opts}=await setup('readOnly')
  opts.status='changed'
  const base=send.getMockImplementation()!
  send.mockImplementation(async(cmd,args)=>{
    if(cmd==='hub_versions_read'){
      const {jobId,offset}=(args as {query:{jobId:string;offset:number}}).query
      const members=['obj-f1','new']
      return {...scope,revision:1,generation:'gen',jobId,offset,nextOffset:null,suggestions:[],unavailable:[],
        files:members.map((stableId,i)=>({...target,stableId,relPath:[i?'新稿.txt':'合同.txt'],size:10,modifiedMs:123})),
        groups:[{id:'group1',name:'合同',members,timeline:members,history:[],source:'hub',finalId:'new',finalAvailable:true,conflict:false,deliveryId:'new'}]}
    }
    return base(cmd,args)
  })
  click('交付记录')
  fireEvent.click(await screen.findByText('核对交付'))
  fireEvent.click(await screen.findByText('查看版本组'))
  const original=await screen.findByText('交付时定稿')
  expect(original.closest('li')?.textContent).toContain('合同.txt')
  expect(original.closest('li')?.textContent).not.toContain('当前定稿')
})

it('交付长清单切换预览、记录和详情回顶并交接键盘焦点，输入不抢焦点',async()=>{
  await setup()
  start(document.querySelector('.hub-pcanvas-folder-toggle')!)
  const page=screen.getByRole('region',{name:'打包交付'})
  const top=()=>{
    expect(page.scrollTop).toBe(0)
    expect(document.activeElement).toBe(page.querySelector('.delivery-body'))
  }
  await fill()
  page.scrollTop=3000
  screen.getByLabelText('接收对象').focus()
  change('接收对象','验收组')
  expect(document.activeElement).toBe(screen.getByLabelText('接收对象'))
  expect(page.scrollTop).toBe(3000)
  await preflight()
  top()
  page.scrollTop=2700
  await act(async()=>{click('确认生成 1 项')})
  await screen.findByText('交付包校验通过')
  top()
  page.scrollTop=1480
  click('全部交付记录')
  await screen.findByText('核对交付')
  top()
  page.scrollTop=410
  click('核对交付')
  await screen.findByText('交付包校验通过')
  top()
})

it.each(['unchanged','unavailable','replaced'])('记录定位仅使用核验过的文件身份 %s',async status=>{
  const {opts}=await setup('readOnly')
  if (status==='unavailable') opts.status=status
  click('交付记录')
  fireEvent.click(await screen.findByText('核对交付'))
  await screen.findByText('交付包校验通过')
  if(status==='unavailable'){
    expect(screen.getByText('原件暂不可核实')).toBeTruthy()
    expect(screen.queryByRole('button',{name:/定位|查看版本/})).toBeNull()
    expect(screen.queryByText(/f1\/合同/)).toBeNull()
    return
  }
  opts.replacement=status==='replaced'
  click('定位原件')
  if(opts.replacement) await screen.findAllByText('目录身份已变化')
  else await waitFor(()=>expect(document.activeElement?.closest('[data-canvas-node-key]')?.getAttribute('data-canvas-node-key'))
    .toBe('node:f1::合同.txt'))
  expect(send).toHaveBeenCalledWith('hub_target_resolve',expect.objectContaining({query:expect.objectContaining({
    folderId:'f1',selector:{by:'record',stableId:'obj-f1'}})}))
})

it('子分支交付仅预检分支内文件，旧稿阻断且排除重演不丢子目录，取消不写',async()=>{
  const {mount}=fixture()
  const base=send.getMockImplementation()!
  send.mockImplementation(async(cmd,args)=>{
    const {folderId,query}=args as {folderId:string;query:{folderId:string;exclude:string[]}}
    if(cmd==='hub_project_folder_entries' && folderId==='f1')return {folderId,relPath:[],totalCount:1,truncated:false,
      entries:[{name:'图纸',kind:'folder',relPath:['图纸'],childCount:2,modifiedAt:null,sizeBytes:null,ext:''}]}
    if(cmd==='hub_target_resolve')return {...target,kind:'folder',folderId:query.folderId,stableId:'dir-'+query.folderId,
      relPath:[query.folderId==='f1'?'图纸':'交接']}
    if(cmd==='hub_delivery_preview'){
      const old={...item,finalId:null,sha256:null,blockedReason:'NOT_FINAL',relPath:['图纸','合同.txt']}
      const file={...item,finalId:'new',stableId:'new',outputName:'定稿.txt',relPath:['图纸','定稿.txt']}
      return {previewId:'package1',mode:'folder',outputName:'送审',risks:[],canApply:!!query.exclude.length,items:query.exclude.length?[file]:[old,file]}
    }
    return base(cmd,args)
  })
  await mount()
  start(document.querySelector('[data-canvas-node-key="node:f1::图纸"] [data-nav-path]')!)
  await fill()
  fireEvent.click(await screen.findByRole('checkbox',{name:/图纸/}))
  change('子目录（可选）','交接')
  change('输出格式','folder')
  await preflight()
  expect(screen.getByText(/非当前定稿/)).toBeTruthy()
  expect(screen.queryByText(/确认生成/)).toBeNull()
  await act(async()=>{click('排除全部阻断项')})
  expect(calls('preview')[1]?.[1]).toMatchObject({query:{mode:'folder',exclude:['obj-f1'],
    selection:[{folderId:'f1',kind:'folder',stableId:'dir-f1'}],destination:{folderId:'f2',kind:'folder',stableId:'dir-f2'}}})
  expect(screen.getByText(/交接\/送审/)).toBeTruthy()
  click('返回修改')
  click('返回项目')
  expect(calls('apply')).toHaveLength(0)
})

it.each(['UNVERIFIED','RESTRICTED'])('失联或受限项 %s 不泄露来源，排除重演后重新确认其余风险',async reason=>{
  const {opts}=await setup()
  opts.risk=true
  opts.blocked=true
  const base=send.getMockImplementation()!
  send.mockImplementation(async (cmd,args)=>{
    const reply=await base(cmd,args)
    if(cmd==='hub_delivery_preview'){
      const blocked=(reply as {items:{blockedReason:string|null}[]}).items[1]
      if(blocked) blocked.blockedReason=reason
    }
    return reply
  })
  start(document.querySelector('.hub-pcanvas-folder-toggle')!)
  await fill()
  await preflight()
  const masked=screen.getByText('已隐藏来源 2').closest('.delivery-row')!
  expect(masked.textContent).toMatch(reason==='UNVERIFIED'?/来源失联.*排除/:/受限或敏感.*重叠授权.*正文.*元数据/)
  expect(masked.textContent).not.toMatch(/private|SHA-256|合同.txt/)
  expect(screen.queryByRole('checkbox',{name:/我已核对/})).toBeNull()
  expect(screen.queryByText(/确认生成/)).toBeNull()
  await act(async()=>{fireEvent.click(within(masked as HTMLElement).getByText('排除'))})
  expect(calls('preview')[1]?.[1]).toMatchObject({query:{exclude:['private']}})
  expect((screen.getByRole('checkbox',{name:/我已核对/}) as HTMLInputElement).checked).toBe(false)
  expect(screen.getByText('确认生成 1 项').hasAttribute('disabled')).toBe(true)
  expect(calls('apply')).toHaveLength(0)
})

it('受限输出名称与清单隐藏规则拒绝预检，原输入可改，不显示异常路径',async()=>{
  await setup()
  const base=send.getMockImplementation()!
  send.mockImplementation(async(cmd,args)=>{
    if(cmd==='hub_delivery_preview' && (args as {query:{outputName:string}}).query.outputName==='内部交接'){
      throw {code:'INVALID_INPUT',message:'/Users/local/private/path'}
    }
    return base(cmd,args)
  })
  start(document.querySelector('.hub-pcanvas-folder-toggle')!)
  await fill()
  change('交付包名称','内部交接')
  await preflight()
  const message=screen.getByRole('alert').textContent
  expect(message).toMatch(/交付包名称.*敏感.*清单.*隐藏/)
  expect(message).not.toContain('/Users/')
  expect(screen.getByDisplayValue('内部交接')).toBeTruthy()
  change('交付包名称','送审')
  await preflight()
  expect(screen.getByText('确认生成 1 项')).toBeTruthy()
  expect(calls('apply')).toHaveLength(0)
})

it.each(['DELIVERY_STAGING_REMAINS','DELIVERY_OUTPUT_UNRECORDED'])('交付部分失败 %s 保留核对目标及包名，不重试、误删或报成功，撤权后不再显示原目录',async code=>{
  const {opts}=await setup()
  opts.fail=code
  const base=send.getMockImplementation()!
  send.mockImplementation(async(cmd,args)=>{
    const value=await base(cmd,args)
    if(cmd==='hub_target_resolve' && (args as {query:{folderId:string}}).query.folderId==='f2')
      return {...value as object,relPath:['验收现场','归档']}
    return value
  })
  start(document.querySelector('.hub-pcanvas-folder-toggle')!)
  await fill()
  change('子目录（可选）','验收现场/归档')
  await preflight()
  await act(async()=>{click('确认生成 1 项')})
  const alert=screen.getByRole('alert').textContent
  expect(alert).toMatch(code==='DELIVERY_STAGING_REMAINS'?/未发布.*隐藏.*暂存/:/已发布.*核实.*记录/)
  expect(alert).toContain('未自动重试')
  expect(alert).toContain('f2/验收现场/归档/送审.zip')
  expect(alert).not.toContain('/secret/')
  expect(screen.queryByText(/已生成本地交付包|交付包校验通过|确认生成|预检交付/)).toBeNull()
  expect(screen.getByDisplayValue('验收组')).toBeTruthy()
  expect(calls('apply')).toHaveLength(1)
  expect(calls('check')).toHaveLength(0)
  expect(send.mock.calls.filter(([cmd])=>/delete|remove|trash/.test(cmd))).toHaveLength(0)
  await act(async()=>window.dispatchEvent(new Event('folderweave-hub-roots-changed')))
  expect(document.body.textContent).not.toContain('验收现场')
  expect(screen.queryByDisplayValue('验收现场/归档')).toBeNull()
  expect(calls('apply')).toHaveLength(1)
})
