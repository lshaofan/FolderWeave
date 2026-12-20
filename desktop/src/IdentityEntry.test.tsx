// @vitest-environment jsdom
import { cleanup, fireEvent, render, screen, waitFor } from '@testing-library/react'
import { afterEach, expect, it, vi } from 'vitest'
import { invoke } from '@tauri-apps/api/core'
import { App } from './App'
import fixture from '../../tests/desktop-v1.json'
import identity from '../../tests/identity-v1.json'
import overview from '../../tests/overview-v1.json'

vi.mock('@tauri-apps/api/core',()=>({invoke:vi.fn()}))
const host=vi.mocked(invoke)
afterEach(()=>{cleanup();host.mockReset();localStorage.clear()})
const page={...fixture.folder,tabId:'copy',layoutKey:'space-copy',identity:'pending'}
const button=(name:string)=>screen.findByRole('button',{name})
async function launch(){
  const capabilities=['workspace','folder','layout','overview','catalog','identity','tasks']
  host.mockImplementation(async(name,args)=>{
    if(name==='workspace_current')return fixture.workspace
    if(name==='folder_pick')return page
    if(name==='identity_preview')return identity.preview
    if(name==='identity_apply')return {...page,cursor:'new',identity:(args as {action:string}).action==='readOnly'?'readOnly':undefined}
    if(name==='catalog_read')return {records:[],revision:'r1'}
    if(name==='overview_current')return overview.empty
    if(name==='tasks_list')return {version:1,revision:'1',tasks:[],mode:'balanced',effectiveMode:'balanced',lowDisk:false,lowBattery:false,concurrency:2}
    if(name==='tasks_exit')return {version:1,active:1}
    return null
  })
  render(<App language="zh" connect={async()=>({protocol:1,version:'test',capabilities})}/>)
  fireEvent.click(await button('打开文件夹'))
}
it('先处理副本，再用新游标读目录；临时只读不打开编辑工具',async()=>{
  await launch()
  const readOnly=await button('临时只读')
  expect(host.mock.calls.some(([name])=>['overview_current','catalog_read','identity_apply'].includes(name))).toBe(false)
  fireEvent.click(readOnly)
  await screen.findByText('临时只读')
  await waitFor(()=>expect(host).toHaveBeenCalledWith('catalog_read',expect.objectContaining({cursor:'new'})))
  expect(host).toHaveBeenCalledWith('identity_apply',{version:1,session:fixture.workspace.session,cursor:page.cursor,token:identity.preview.token,action:'readOnly'})
  expect(screen.queryByRole('button',{name:'任务中心'})).toBeNull()
  expect(screen.queryByRole('button',{name:'新建画布'})).toBeNull()
})

it('确认迁址需要二次确认，冲突后重新核对再做决定',async()=>{
  await launch()
  fireEvent.click(await button('确认迁址'))
  expect(host.mock.calls.some(([name])=>name==='identity_apply')).toBe(false)
  fireEvent.click(await button('取消'))
  fireEvent.click(await button('确认迁址'))
  host.mockRejectedValueOnce(identity.conflict)
  fireEvent.click(await button('使用新位置'))
  expect((await screen.findByRole('alert')).textContent).toContain('重新核对')
  expect(screen.queryByRole('button',{name:'创建独立副本'})).toBeNull()
  fireEvent.click(await button('重新核对'))
  fireEvent.click(await button('创建独立副本'))
  await button('任务中心')
  expect(host).toHaveBeenCalledWith('identity_apply',expect.objectContaining({action:'fork'}))
})
it('从总览进入任务中心，窗口退出须明确确认，取消退出保留工作',async()=>{
  await launch()
  fireEvent.click(await button('创建独立副本'))
  fireEvent.click(await button('任务中心'))
  await screen.findByText('暂无扫描任务')
  fireEvent(window,new Event('folderweave-tasks-close-blocked'))
  fireEvent.click(await button('继续运行'))
  expect(host.mock.calls.some(([name])=>name==='tasks_request_close')).toBe(false)
  fireEvent(window,new Event('folderweave-tasks-close-blocked'))
  fireEvent.click(await button('取消任务并关闭'))
  await waitFor(()=>expect(host).toHaveBeenCalledWith('tasks_request_close',expect.objectContaining({version:1})))
  expect(host).toHaveBeenCalledWith('tasks_exit',expect.objectContaining({confirmed:true}))
})
