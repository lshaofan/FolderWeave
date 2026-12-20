// @vitest-environment jsdom
import { cleanup, fireEvent, render, screen, waitFor } from '@testing-library/react'
import { afterEach, expect, it, vi } from 'vitest'
import { invoke } from '@tauri-apps/api/core'
import { App } from './App'
import fixture from '../../tests/desktop-v1.json'
import overview from '../../tests/overview-v1.json'
import graph from '../../tests/graph-v1.json'

vi.mock('@tauri-apps/api/core', () => ({invoke:vi.fn()}))
const request = vi.mocked(invoke)
afterEach(()=>{cleanup();request.mockReset();localStorage.clear()})

const source = {...fixture.folder,breadcrumbs:['来源'],tabId:'tab2',cursor:'s',layoutKey:'k2'}
const owner = {...fixture.folder,breadcrumbs:['图册'],tabId:'tab1',cursor:'g',layoutKey:'k1'}
const button=(name:string)=>screen.findByRole('button',{name})

it('opens the saved canvas and resolves file references against the authorized source tab',async()=>{
  let picked=0
  request.mockImplementation(async (name,args)=>{
    const cursor=(args as {cursor?:string})?.cursor
    if(name==='workspace_current')return fixture.workspace
    if(name==='folder_pick')return picked++?owner:source
    if(name==='overview_current')return cursor==='g'?overview.saved:overview.empty
    if(name==='graph_current')return {...graph.empty,nodes:[{id:'n',kind:'fileReference',label:'草图.png',state:'ready'}]}
    if(name==='graph_locate')return graph.locate
    if(name==='catalog_read')return {revision:'1',records:[]}
    if(name==='layout_current')return {revision:'0',layout:null}
    return null
  })
  render(<App language="zh" connect={async()=>({protocol:1,version:'test',capabilities:['workspace','folder','layout','overview','graph']})}/>)
  fireEvent.click(await button('打开文件夹'))
  await button('浏览文件')
  fireEvent.click(await button('打开文件夹'))
  fireEvent.click(await button('草图.png'))
  fireEvent.click(await button('定位来源'))
  await waitFor(()=>expect(screen.getByRole('button',{name:'草图.png'}).getAttribute('aria-pressed')).toBe('true'))
  expect(request.mock.calls.some(([name])=>name==='layout_restore')).toBe(false)
})

it('keeps an unsaved node even if another window changes the active canvas',async()=>{
  let other=false
  request.mockImplementation(async name=>{
    if(name==='workspace_current')return fixture.workspace
    if(name==='folder_pick')return owner
    if(name==='overview_current')return other?overview.empty:overview.saved
    if(name==='graph_current')return graph.empty
    if(name==='catalog_read')return {revision:'1',records:[]}
    return null
  })
  render(<App language="zh" connect={async()=>({protocol:1,version:'test',capabilities:['workspace','folder','layout','overview','graph']})}/>)
  fireEvent.click(await button('打开文件夹'))
  await screen.findByText('画布为空')
  fireEvent.click(await button('添加节点'))
  const field=await screen.findByLabelText('名称') as HTMLInputElement
  fireEvent.change(field,{target:{value:'我的草稿'}})
  other=true
  fireEvent(window,new CustomEvent('folderweave-change',{detail:{kind:'project',tabId:'other',layoutKey:'k1'}}))
  await waitFor(()=>expect(request.mock.calls.filter(([name])=>name==='graph_current').length).toBeGreaterThan(1))
  expect((screen.getByLabelText('名称') as HTMLInputElement).value).toBe('我的草稿')
  fireEvent.click(await button('取消'))
  await waitFor(()=>expect(screen.queryByRole('button',{name:'添加节点'})).toBeNull())
})

it('opens a referenced canvas using the verified root page instead of the previous nested cursor', async () => {
  let picked=0
  const nested={...source,breadcrumbs:['来源','下级']}
  const root={...source,cursor:'verified'}
  request.mockImplementation(async (name,args)=>{
    const cursor=(args as {cursor?:string})?.cursor
    if(name==='workspace_current')return fixture.workspace
    if(name==='folder_pick')return picked++?owner:nested
    if(name==='overview_current')return cursor==='s'?overview.empty:overview.saved
    if(name==='overview_update')return overview.saved
    if(name==='graph_current')return cursor==='verified'?graph.empty:
      {...graph.empty,nodes:[{id:'n',kind:'canvasReference',label:'目标画布',state:'ready'}]}
    if(name==='graph_locate')return {version:1,tabId:'tab2',path:[],canvasId:overview.saved.canvasId,page:root}
    if(name==='catalog_read')return {revision:'1',records:[]}
    return null
  })
  render(<App language="zh" connect={async()=>({protocol:1,version:'test',capabilities:['workspace','folder','layout','overview','graph']})}/>)
  fireEvent.click(await button('打开文件夹'))
  await button('浏览文件')
  fireEvent.click(await button('打开文件夹'))
  fireEvent.click(await button('目标画布'))
  fireEvent.click(await button('定位来源'))
  await screen.findByText('画布为空')
  expect(request).toHaveBeenCalledWith('overview_update',{session:fixture.workspace.session,cursor:'verified',
    edit:{version:1,revision:overview.saved.revision,kind:'canvas',id:overview.saved.canvasId}})
})
