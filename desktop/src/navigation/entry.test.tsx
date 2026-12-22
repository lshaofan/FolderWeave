// @vitest-environment jsdom
import { cleanup, fireEvent, render, screen, waitFor, within } from '@testing-library/react'
import { afterEach, expect, it, vi } from 'vitest'
import { invoke } from '@tauri-apps/api/core'
import { App } from '../App'
import fixture from '../../../tests/desktop-v1.json'
import metadata from '../../../tests/metadata-v1.json'
import overview from '../../../tests/overview-v1.json'

vi.mock('@tauri-apps/api/core',()=>({invoke:vi.fn()}))
const host=vi.mocked(invoke)
afterEach(()=>{cleanup();host.mockReset();localStorage.clear()})
const page={...fixture.folder,tabId:'tab',layoutKey:'space-folder'}
const capabilities=['workspace','folder','layout','overview','graph','smart','search','catalog','metadata','inbox','graphSearch','directoryLinks']
const button=(name:string)=>screen.findByRole('button',{name})
function launch(){
  const records=[{id:'doc1',kind:'file',path:['合成草稿.md'],state:'present',size:46}]
  let canvasId:string|null=null
  host.mockImplementation(async (name,args)=>{
    if(name==='workspace_current')return fixture.workspace
    if(name==='folder_pick')return page
    if(name==='layout_current')return {revision:'1',layout:null}
    if(name==='catalog_read')return {revision:'1',records}
    if(name==='overview_current')return {...overview.saved,canvasId}
    if(name==='overview_update'){canvasId=(args as {edit:{id:string}}).edit.id;return {...overview.saved,canvasId}}
    if(name==='graph_current')return {version:1,revision:'1',nodes:[],edges:[],canSave:true}
    if(name==='metadata_current')return {data:(args as {scope:string}).scope==='project'?metadata.view:null,projects:[]}
    if(name==='inbox_current')return {version:1,canEdit:true,revision:'1',items:[],watching:[]}
    if(name==='smart_current')return {version:1,revision:'1',canEdit:true,folders:[{id:'smart1',name:'图纸待审',query:'tag:需复核'}]}
    if(name==='search_read')return {version:1,revision:'1',hits:records.map(r=>({...r,tabId:'tab',root:'文档',recordId:r.id,source:'name',ranges:[]})),total:records.length,indexed:1,bytes:0,scopes:[]}
    return null
  })
  render(<App language="zh" connect={async()=>({protocol:1,version:'test',capabilities})}/>)
  return records
}
async function openPalette(){
  fireEvent.click(await button('打开文件夹'))
  await button('浏览文件')
  const trigger=await button('命令面板')
  await waitFor(()=>expect((trigger as HTMLButtonElement).disabled).toBe(false))
  fireEvent.keyDown(window,{key:'p',metaKey:true,shiftKey:true})
  return within(await screen.findByRole('dialog'))
}
it('从命令面板选择本空间智能文件夹，沿用授权的搜索入口',async()=>{
  launch()
  const menu=await openPalette()
  const input=menu.getByRole('searchbox')
  fireEvent.change(input,{target:{value:'图纸待审'}})
  await menu.findByText('图纸待审')
  fireEvent.keyDown(input,{key:'Enter'})
  const query=await screen.findByRole('searchbox',{name:'搜索文件'})
  expect((query as HTMLInputElement).value).toBe('tag:需复核')
  await waitFor(()=>expect(host).toHaveBeenCalledWith('search_read',expect.objectContaining({query:'tag:需复核'})))
})

it('跳转到项目模板，只选中已有模板，不写入元数据',async()=>{
  launch()
  const menu=await openPalette()
  const field=menu.getByRole('searchbox')
  fireEvent.change(field,{target:{value:'合同摘要'}})
  await menu.findByText('合同摘要')
  fireEvent.keyDown(field,{key:'Enter'})
  const current=await screen.findByText('合同摘要',{selector:'strong'})
  expect(current.closest('[aria-current=true]')).not.toBeNull()
  expect(host.mock.calls.some(([name])=>name==='metadata_apply')).toBe(false)
})

it('从命令打开另一张画布并在执行时重验归属',async()=>{
  launch()
  const menu=await openPalette()
  const field=menu.getByRole('searchbox')
  fireEvent.change(field,{target:{value:'创意草图'}})
  await menu.findByText('创意草图')
  fireEvent.keyDown(field,{key:'Enter'})
  await waitFor(()=>expect(host).toHaveBeenCalledWith('graph_current',expect.objectContaining({canvasId:overview.saved.canvasId})))
  expect(host.mock.calls.filter(([name])=>name==='overview_current').length).toBeGreaterThanOrEqual(3)
})

it('打开收集箱不要求先有项目，返回后恢复工具栏焦点',async()=>{
  launch()
  fireEvent.click(await button('收集箱'))
  const inbox=within(await screen.findByRole('region',{name:'收集箱'}))
  await inbox.findByText('暂无待整理资料')
  fireEvent.click(inbox.getByRole('button',{name:'返回'}))
  const trigger=await button('收集箱')
  await waitFor(()=>expect(document.activeElement).toBe(trigger))
  expect(host.mock.calls.some(([name])=>name==='folder_pick'||name==='inbox_apply')).toBe(false)
})

it('收藏搜索结果只写标识，重新打开面板时按授权目录核对文件身份',async()=>{
  const records=launch()
  fireEvent.click(await button('打开文件夹'))
  await button('浏览文件')
  fireEvent.click(await button('搜索文件'))
  const input=await screen.findByRole('searchbox',{name:'搜索文件'})
  fireEvent.change(input,{target:{value:'合成草稿'}})
  fireEvent.click(await button('收藏 · 合成草稿.md'))
  fireEvent.keyDown(input,{key:'Escape'})
  expect(JSON.stringify(localStorage)).not.toContain('合成草稿')
  records[0]!.path=['改名后.md']
  fireEvent.click(await button('命令面板'))
  const menu=within(await screen.findByRole('dialog'))
  await menu.findByText('改名后.md')
  records.length=0
  fireEvent(window,new Event('folderweave-catalog'))
  await waitFor(()=>expect(menu.queryByText('改名后.md')).toBeNull())
  expect(host.mock.calls.some(([name])=>name==='layout_restore')).toBe(false)
})

it('统一搜索允许仅命中关系，回车前按修订复核，失效立即撤下且不切图',async()=>{
  launch()
  const original=host.getMockImplementation()!
  const edge={tabId:'tab',canvasId:overview.saved.canvases[0]!.id,revision:'r1',kind:'edge',edgeId:'edge1',label:'评审关联',detail:'画布'}
  let present=true
  host.mockImplementation(async(name,args)=>{
    if(name==='graph_search'){
      if((args as {exact?:unknown}).exact)present=false
      return {version:1,hits:present?[edge]:[],truncated:false}
    }
    if(name==='search_read')return {...await original(name,args) as object,hits:[],total:0}
    return original(name,args)
  })
  fireEvent.click(await button('打开文件夹'))
  await button('浏览文件')
  const search = await waitFor(() => {
    const existing = screen.queryByRole('searchbox')
    if (existing) return existing
    fireEvent.keyDown(window, { key: 'k', metaKey: true })
    return screen.getByRole('searchbox')
  })
  fireEvent.change(search,{target:{value:'评审'}})
  await screen.findByText('评审关联')
  fireEvent.keyDown(search,{key:'Enter'})
  await waitFor(()=>expect(screen.queryByText('评审关联')).toBeNull())
  expect(host).toHaveBeenCalledWith('graph_search',expect.objectContaining({exact:expect.objectContaining({revision:'r1',edgeId:'edge1'})}))
  expect(host.mock.calls.some(([name])=>name==='overview_update')).toBe(false)
})

it('文件浏览器侧栏按偏好查看最近并清空，不删除原件',async()=>{
  launch()
  fireEvent.click(await button('打开文件夹'))
  fireEvent.click(await button('浏览文件'))
  fireEvent.click(await button('收藏与最近'))
  const rail=within(await screen.findByRole('navigation',{name:'收藏与最近'}))
  const section=await rail.findByRole('button',{name:'最近'})
  fireEvent.click(section)
  expect(section.getAttribute('aria-expanded')).toBe('false')
  fireEvent.click(section)
  fireEvent.click(await rail.findByRole('button',{name:'清除最近记录'}))
  expect(rail.queryByRole('button',{name:'最近'})).toBeNull()
  expect(host.mock.calls.some(([name])=>name==='folder_close')).toBe(false)
})

it('已收藏主题即使不在前 256 条也能按标识重读，失效后从面板移除',async()=>{
  const canvasId=overview.saved.canvases[0]!.id
  const nodeId='topic257'
  localStorage.setItem('folderweave.commands.v1.a',JSON.stringify({favorites:['topic:space-folder:'+canvasId+':'+nodeId]}))
  launch()
  const original=host.getMockImplementation()!
  let subscriptionId='',removed=false
  host.mockImplementation(async(name,args)=>{
    if(name!=='graph_search')return original(name,args)
    const request=args as {subscriptionId?:string;saved?:object[]}
    if(request.subscriptionId)subscriptionId=request.subscriptionId
    if(request.saved){
      expect(request.saved).toEqual([{tabId:'tab',canvasId,nodeId}])
      return {version:1,truncated:false,hits:removed?[]:[{tabId:'tab',canvasId,nodeId,kind:'topic',revision:'r1',label:'图外主题',detail:'画布'}]}
    }
    return {version:1,truncated:true,hits:[]}
  })
  const modal=await openPalette()
  await modal.findByRole('button',{name:'图外主题'})
  removed=true
  fireEvent(window,new CustomEvent('folderweave-graph-search',{detail:{subscriptionId}}))
  expect(modal.queryByRole('button',{name:'图外主题'})).toBeNull()
  await waitFor(()=>expect(host.mock.calls.filter(([n,a])=>n==='graph_search'&&a&&'saved' in a&&a.saved)).toHaveLength(2))
  expect(modal.queryByRole('button',{name:'图外主题'})).toBeNull()
})

it('统一搜索可带着查询转到命令和设置',async()=>{
  launch()
  fireEvent.click(await button('打开文件夹'))
  await button('浏览文件')
  fireEvent.keyDown(window,{key:'k',metaKey:true})
  fireEvent.change(await screen.findByRole('searchbox'),{target:{value:'快捷键'}})
  fireEvent.click(await button('搜索命令与设置'))
  const commands=within(await screen.findByRole('dialog'))
  expect((commands.getByRole('searchbox') as HTMLInputElement).value).toBe('快捷键')
  expect(commands.getAllByRole('button',{name:'快捷键设置'}).some(item=>item.classList.contains('command-execute'))).toBe(true)
})

it('文件索引读取失败时仍可在统一搜索选择画布结果',async()=>{
  launch()
  const original=host.getMockImplementation()!
  host.mockImplementation(async(name,args)=>{
    if(name==='search_read')throw {code:'READ_FAILED'}
    if(name==='graph_search')return {version:1,truncated:false,hits:[
      {tabId:'tab',canvasId:overview.saved.canvases[0]!.id,revision:'r1',kind:'canvas',label:'评审图',detail:'项目'}]}
    return original(name,args)
  })
  fireEvent.click(await button('打开文件夹'))
  await button('浏览文件')
  fireEvent.click(await button('收藏与最近'))
  await screen.findByRole('navigation',{name:'收藏与最近'})
  fireEvent.click(await button('收藏与最近'))
  fireEvent.keyDown(window,{key:'k',metaKey:true})
  fireEvent.change(await screen.findByRole('searchbox'),{target:{value:'评审'}})
  await screen.findByText(/无法读取当前索引/)
  fireEvent.click(await screen.findByText('评审图'))
  await waitFor(()=>expect(screen.queryByRole('searchbox')).toBeNull())
})

it('总览收藏失效时保留抽屉和提示，Esc 把焦点交还星标',async()=>{
  localStorage.setItem('folderweave.commands.v1.a',JSON.stringify({favorites:['smart:smart1']}))
  launch()
  fireEvent.click(await button('打开文件夹'))
  const trigger=await button('收藏与最近')
  fireEvent.click(trigger)
  const rail=within(await screen.findByRole('navigation',{name:'收藏与最近'}))
  const smart=await rail.findByRole('button',{name:'图纸待审'})
  const original=host.getMockImplementation()!
  host.mockImplementation(async(name,args)=>name==='smart_current'?{version:1,revision:'2',canEdit:true,folders:[]}:original(name,args))
  fireEvent.click(smart)
  await rail.findByText('无法完成操作，请重试')
  const close=await button('关闭')
  close.focus()
  fireEvent.keyDown(close,{key:'Escape'})
  expect(screen.queryByRole('navigation',{name:'收藏与最近'})).toBeNull()
  await waitFor(()=>expect(document.activeElement).toBe(trigger))
})

it('首次导图选中文件，主动收集使用记录标识，同一来源冲突不改原件',async()=>{
  launch()
  const original=host.getMockImplementation()!
  host.mockImplementation(async(name,args)=>{
    if(name==='overview_current')return {...overview.saved,canvasId:null,remembered:'mindMap'}
    if(name==='inbox_apply')throw {code:'DUPLICATE_NAME'}
    return original(name,args)
  })
  fireEvent.click(await button('打开文件夹'))
  const map=within(await screen.findByRole('region',{name:'目录导图'}))
  fireEvent.click(await map.findByRole('button',{name:'合成草稿.md'}))
  const detail=within(await screen.findByRole('complementary',{name:'条目详情'}))
  expect(host.mock.calls.some(([name])=>name==='inbox_apply')).toBe(false)
  fireEvent.click(await detail.findByRole('button',{name:'加入收集箱'}))
  await screen.findByText('该条目已在收集箱中')
  expect(host).toHaveBeenCalledWith('inbox_apply',expect.objectContaining({
    revision:'1',edit:{op:'source',tabId:'tab',recordId:'doc1'}}))
  expect(host.mock.calls.some(([name])=>name==='project_save'||name==='graph_apply')).toBe(false)
})

it('从独立画布跳往目录树前重新检查来源，替换的记录不会按旧名称定位',async()=>{
  const records=launch()
  const original=host.getMockImplementation()!
  host.mockImplementation(async(name,args)=>{
    if(name==='graph_current')return {version:1,revision:'1',canSave:true,nodes:[
      {id:'link',kind:'fileReference',label:'合成草稿.md',state:'ready',source:{tabId:'tab',recordId:'doc1'}}],edges:[]}
    if(name==='sharing_status')return {state:'local',editor:null,generation:null}
    return original(name,args)
  })
  const menu=await openPalette()
  fireEvent.click(await menu.findByRole('button',{name:'创意草图'}))
  await waitFor(()=>expect(document.querySelector('[data-node-id="link"]')).not.toBeNull())
  fireEvent.click(document.querySelector('[data-node-id="link"]')!)
  const tree=await button('在文件树中显示')
  records[0]!.id='replacement'
  fireEvent.click(tree)
  await screen.findByText(/目录已变化/)
  expect(host.mock.calls.filter(([name])=>name==='overview_update')).toHaveLength(1)
})
