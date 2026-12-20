// @vitest-environment jsdom
import { act, cleanup, fireEvent, render, screen, waitFor } from '@testing-library/react'
import { afterEach, expect, it, vi } from 'vitest'
import { invoke } from '@tauri-apps/api/core'
import { App } from './App'
import fixture from '../../tests/desktop-v1.json'

vi.mock('@tauri-apps/api/core', () => ({ invoke: vi.fn() }))
const request = vi.mocked(invoke)
afterEach(() => { cleanup(); request.mockReset(); localStorage.clear() })

const page = {...fixture.folder, breadcrumbs:['资料'], tabId:'A', layoutKey:'space1', cursor:'rootA'}
const empty = {version:1,revision:'1',bytes:233,indexed:1,paused:false,cleared:false,total:0,hits:[],scopes:[]}
const answer = {...empty,total:1,hits:[{tabId:'A',recordId:'doc',root:'资料',path:['客户','报价.txt'],kind:'file',size:57,source:'body',excerpt:'签署限期'}]}
async function launch(handle:(command:string,args:Record<string,unknown>)=>unknown) {
  request.mockImplementation(async (name,args)=>{
    if(name==='workspace_current')return fixture.workspace
    if(name==='window_initial')return null
    if(name==='folder_pick')return page
    if(name==='layout_current')return {revision:'0',layout:null}
    if(name==='layout_restore')return {...page,cursor:'next',breadcrumbs:['资料','客户']}
    return handle(name,args as Record<string,unknown>)
  })
  render(<App language="zh" connect={async()=>({protocol:1,version:'test',capabilities:['workspace','folder','layout','search']})}/>)
  fireEvent.click(await screen.findByRole('button',{name:'打开文件夹'}))
  await screen.findByRole('button',{name:'资料'})
  // 目录标题可能先于打开操作完成。等搜索入口可用后再发送唯一一次快捷键。
  await waitFor(()=>expect((screen.getByRole('button',{name:'搜索文件'}) as HTMLButtonElement).disabled).toBe(false))
  fireEvent.keyDown(window,{key:'k',metaKey:true})
  return screen.findByRole('searchbox',{name:'搜索文件'})
}
it('cancels a superseded search, drops its late excerpt and locates a current match',async()=>{
  let finish!:(v:unknown)=>void
  const stale=new Promise(resolve=>{finish=resolve})
  const box=await launch((name,args)=>name!=='search_read'?null:args.query==='旧'?stale:args.query?answer:empty)
  fireEvent.change(box,{target:{value:'旧'}})
  await waitFor(()=>expect(request.mock.calls.some(([name,args])=>name==='search_read'&&(args as {query:string}).query==='旧')).toBe(true))
  fireEvent.change(box,{target:{value:'签署'}})
  await screen.findByText('报价.txt')
  await act(async()=>finish({...answer,hits:[{...answer.hits[0],excerpt:'过期摘要'}]}))
  expect(screen.queryByText('过期摘要')).toBeNull()
  expect(request.mock.calls.some(([name])=>name==='search_cancel')).toBe(true)
  fireEvent.click(screen.getByText('报价.txt'))
  await waitFor(()=>expect(request).toHaveBeenCalledWith('layout_restore',{session:fixture.workspace.session,cursor:'rootA',location:['客户'],name:'报价.txt'}))
  expect(screen.queryByRole('searchbox',{name:'搜索文件'})).toBeNull()
})

it('stops a debounced query and permits revocation without retrying a failed index',async()=>{
  let granted=true
  const box=await launch((name,args)=>{
    if(name==='search_control'){granted=false;return}
    if(name!=='search_read')return
    if(!args.settingsOnly)throw {code:'STALE_REVISION'}
    return {...empty,scopes:granted?[{tabId:'A',path:[],types:['txt']}]:[]}
  })
  fireEvent.change(box,{target:{value:'报价'}})
  fireEvent.click(await screen.findByText('停止搜索'))
  await screen.findByText('搜索已停止')
  fireEvent.focus(window)
  expect(screen.getByText('搜索已停止')).toBeTruthy()
  fireEvent.click(screen.getByText('索引设置'))
  fireEvent.click(await screen.findByText('关闭正文'))
  await screen.findByText('原件正文未开启')
  expect(request).toHaveBeenCalledWith('search_control',{version:1,session:fixture.workspace.session,edit:{action:'text',revision:'1',cursor:'rootA',scope:'root',types:[]}})
  expect(request.mock.calls.some(([name,args])=>name==='search_read'&&(args as {query:string}).query==='报价')).toBe(false)
})

it('opens the overview first and can return to it after browsing',async()=>{
  request.mockImplementation(async name=>{
    if(name==='workspace_current')return fixture.workspace
    if(name==='folder_pick')return page
    if(name==='layout_current')return {revision:'0',layout:null}
    if(name==='overview_current')return {version:1,revision:'1',projectId:null,canCreate:false,defaultView:'mindMap',remembered:null,canvasId:null,canvases:[]}
    if(name==='catalog_read')return {revision:'1',records:[]}
    return null
  })
  render(<App language="zh" connect={async()=>({protocol:1,version:'test',capabilities:['workspace','folder','layout','overview']})}/>)
  fireEvent.click(await screen.findByRole('button',{name:'打开文件夹'}))
  fireEvent.click(await screen.findByRole('button',{name:'浏览文件'}))
  await screen.findByRole('button',{name:'资料'})
  fireEvent.click(screen.getByRole('button',{name:'目录总览'}))
  await screen.findByRole('button',{name:'浏览文件'})
  expect(request.mock.calls.some(([name])=>name==='overview_create')).toBe(false)
})

it('syncs filters in both directions, preserves exclusions and allows correcting a regular expression',async()=>{
  const box=await launch((name,args)=>{
    if(name!=='search_read')return
    if(String(args.query).includes('regex:"["'))throw {code:'INVALID_REGEX'}
    return {...answer,hits:[{...answer.hits[0],source:'name',excerpt:'报价.txt',ranges:[[0,2]]}]}
  })
  fireEvent.change(box,{target:{value:'!旧 "报价 单" ext:pdf project:"客户 A"'}})
  fireEvent.click(screen.getByRole('button',{name:'筛选'}))
  expect((screen.getByLabelText('项目') as HTMLInputElement).value).toBe('客户 A')
  const ext=screen.getByLabelText('扩展名')
  fireEvent.change(ext,{target:{value:'txt'}})
  expect((box as HTMLInputElement).value).toBe('!旧 "报价 单" ext:txt project:"客户 A"')
  const pattern=screen.getByLabelText('正则表达式')
  fireEvent.change(pattern,{target:{value:'['}})
  await screen.findByText(/正则表达式无效/)
  fireEvent.change(pattern,{target:{value:'报价'}})
  expect((await screen.findByText('报价')).tagName).toBe('MARK')
  expect(screen.queryByRole('alert')).toBeNull()
  expect((box as HTMLInputElement).value).toContain('regex:"报价"')
})

it('uses the same search and overview wire examples as the native host',async()=>{
  const {default:contract}=await import('../../tests/search-v1.json')
  const {default:overview}=await import('../../tests/overview-v1.json')
  const {readSearch,controlSearch}=await import('./bridge/search')
  const {readOverview,updateOverview}=await import('./bridge/overview')
  request.mockResolvedValueOnce(contract.view)
  const data=await readSearch('space','query','合同')
  expect(data.hits[0]?.ranges).toEqual([[0,2]])
  expect(request).toHaveBeenLastCalledWith('search_read',{version:contract.version,session:'space',requestId:'query',query:'合同',settingsOnly:false})
  await controlSearch('space',data.revision,{action:'text',cursor:'cursor',scope:'root',types:['txt','md']})
  expect(request).toHaveBeenLastCalledWith('search_control',{version:1,session:'space',edit:contract.edit})
  request.mockResolvedValueOnce(overview.saved)
  const saved=await readOverview('space','cursor')
  expect(saved.canvases[0]?.id).toEqual(saved.canvasId)
  await updateOverview('space','cursor',saved.revision,{kind:'reset'})
  expect(request).toHaveBeenLastCalledWith('overview_update',{session:'space',cursor:'cursor',edit:overview.reset})
})

it('edits negative filters and free-word exclusions without modifying positive constraints',async()=>{
  const box=await launch(name=>name==='search_read'?empty:null)
  fireEvent.change(box,{target:{value:'EXT:txt !ext:log !旧版'}})
  fireEvent.click(screen.getByRole('button',{name:'筛选'}))
  expect((screen.getByLabelText('扩展名') as HTMLInputElement).value).toBe('txt')
  fireEvent.click(screen.getByRole('button',{name:'排除'}))
  expect((screen.getByLabelText('扩展名') as HTMLInputElement).value).toBe('log')
  fireEvent.change(screen.getByLabelText('扩展名'),{target:{value:'md'}})
  fireEvent.change(screen.getByLabelText('排除词'),{target:{value:'旧 版'}})
  expect((box as HTMLInputElement).value).toBe('EXT:txt !ext:md !"旧 版"')
})
it('rejects unknown host reply versions before rendering any search excerpts',async()=>{
  const box=await launch(name=>name==='search_read'?{...answer,version:9}:null)
  fireEvent.change(box,{target:{value:'旧'}})
  await screen.findByRole('alert')
  expect(screen.queryByText('签署限期')).toBeNull()
})

it('can pause indexing for the active workspace and reenable it independently of file grants',async()=>{
  let paused=false
  await launch((name,args)=>{
    if(name==='search_control'){paused=(args.edit as {paused:boolean}).paused;return}
    return {...empty,workspacePaused:paused}
  })
  fireEvent.click(screen.getByText('索引设置'))
  fireEvent.click(await screen.findByText('暂停整个工作空间'))
  await screen.findByText('恢复工作空间索引')
  expect(screen.queryByText('应用授权')).toBeNull()
  fireEvent.click(screen.getByText('恢复工作空间索引'))
  await screen.findByText('应用授权')
  expect(request).toHaveBeenCalledWith('search_control',{session:fixture.workspace.session,version:1,edit:{revision:'1',action:'workspace',paused:true}})
})

it('offers only workspace actions when no folder is open',async()=>{
  request.mockImplementation(async name=>{
    if(name==='workspace_current')return fixture.workspace
    if(name==='search_read')return empty
    return null
  })
  render(<App language="zh" connect={async()=>({protocol:1,version:'test',capabilities:['workspace','folder','layout','search']})}/>)
  fireEvent.click(await screen.findByRole('button',{name:'搜索文件'}))
  fireEvent.click(screen.getByText('索引设置'))
  await screen.findByText('暂停整个工作空间')
  expect(screen.queryByText('清除索引')).toBeNull()
  expect(screen.queryByText('重建索引')).toBeNull()
  expect(screen.queryByText('应用授权')).toBeNull()
})

it('reads quoted tags, escaped regex and exclusions from the native query corpus',async()=>{
  const {default:corpus}=await import('../../tests/search-query-v1.json')
  const {SearchFilters}=await import('./SearchFilters')
  const update=vi.fn()
  const sample=(prefix:string)=>corpus.queries.find(row=>row.input.startsWith(prefix))!.input
  const filters=(query:string)=><SearchFilters query={query} language="zh" update={update}/>
  const {rerender}=render(filters(sample('ext:pdf type:')))
  expect((screen.getByLabelText('标签') as HTMLInputElement).value).toBe('进行 中')
  const pattern=sample('regex:"编号')
  rerender(filters(pattern))
  const regex=screen.getByLabelText('正则表达式') as HTMLInputElement
  expect(regex.value).toBe(String.raw`编号\d+\.TXT$`)
  fireEvent.change(regex,{target:{value:regex.value+'a'}})
  expect(update).toHaveBeenLastCalledWith(String.raw`regex:"编号\\d+\\.TXT$a"`)
  rerender(filters(sample('重庆音乐')))
  fireEvent.click(screen.getByRole('button',{name:'排除'}))
  expect((screen.getByLabelText('排除词') as HTMLInputElement).value).toBe('草稿')
})
