// @vitest-environment jsdom
import { act, cleanup, fireEvent, render, screen, waitFor } from '@testing-library/react'
import { afterEach, expect, it, vi } from 'vitest'
import { invoke } from '@tauri-apps/api/core'
import { SearchPage } from './SearchPage'
import fixture from '../../tests/desktop-v1.json'
import contract from '../../tests/smart-v1.json'

vi.mock('@tauri-apps/api/core', () => ({invoke: vi.fn()}))
const request = vi.mocked(invoke)
afterEach(() => { cleanup(); request.mockReset() })
const root = {...fixture.folder,storageHint:'project' as const,entries:[],tabId:'root',cursor:'cursor'}
const props = {smart:true,session:'space',active:root,pages:[root],language:'zh' as const,
  onExpired:vi.fn(),onLocate:vi.fn(),onClose:vi.fn()}
const saved = {id:'one',name:'交付检查',query:'attr:"负责人=李 明" tag:合同 status:inProgress !旧版'}
const first = {version:1,revision:'r1',canEdit:true,folders:[saved]}
function results(total:number) {
  return {version:1,revision:'s',workspacePaused:false,paused:false,cleared:false,bytes:40,indexed:4,total,
    scopes:[],hits:Array.from({length:total},(_,i)=>({recordId:String(i),tabId:'root',root:'项目',path:[i+'.txt'],kind:'file',source:'name',excerpt:'',ranges:[]}))}
}
const button=(name:string)=>screen.getByRole('button',{name})
const folders=()=>screen.findByRole('combobox',{name:'智能文件夹'})
it('saves only the expression, opens it again and updates the count on a tag event',async()=>{
  let current={...first,revision:'0',folders:[] as typeof first.folders}
  let count=2
  request.mockImplementation(async (name,args)=>{
    if(name==='smart_current')return current
    if(name==='smart_apply')return current=first
    if(name==='search_read')return results((args as {query:string}).query===saved.query?count:0)
  })
  const app=render(<SearchPage {...props}/>)
  fireEvent.change(screen.getByRole('searchbox'),{target:{value:saved.query}})
  await screen.findByText('搜索结果 2')
  fireEvent.click(button('保存为智能文件夹'))
  fireEvent.change(screen.getByLabelText('文件夹名称'),{target:{value:saved.name}})
  fireEvent.click(button('保存'))
  await waitFor(()=>expect(request).toHaveBeenCalledWith('smart_apply',{version:1,session:'space',edit:{
    revision:'0',action:'create',name:saved.name,query:saved.query}}))
  await screen.findByRole('option',{name:saved.name})
  app.unmount()
  render(<SearchPage {...props}/>)
  fireEvent.change(await folders(),{target:{value:saved.id}})
  await screen.findByText('搜索结果 2')
  fireEvent.click(button('筛选'))
  expect((screen.getByLabelText('自定义属性') as HTMLInputElement).value).toBe('负责人=李 明')
  count=1
  act(()=>{window.dispatchEvent(new CustomEvent('folderweave-change',{detail:{kind:'project'}}))})
  await screen.findByText('搜索结果 1')
  expect(screen.queryByText('1.txt')).toBeNull()
})

it('updates the saved condition and removes only its definition at the current revision', async () => {
  const {view, update, remove} = contract
  request.mockImplementation(async (name,args) => {
    if (name === 'smart_current') return view
    if (name === 'smart_apply') return (args as {edit:{action:string}}).edit.action === 'update'
      ? {...view, revision:'2', folders:[{id:update.id,name:update.name,query:update.query}]}
      : {...view, revision:'3', folders:[]}
    if (name === 'search_read') return results(0)
  })
  render(<SearchPage {...props}/>)
  fireEvent.change(await folders(),{target:{value:update.id}})
  const query = screen.getByRole('searchbox') as HTMLInputElement
  expect(query.value).toBe(view.folders[0]!.query)
  fireEvent.change(query,{target:{value:update.query}})
  fireEvent.click(button('更新条件'))
  fireEvent.change(screen.getByLabelText('文件夹名称'),{target:{value:update.name}})
  fireEvent.click(button('保存'))
  await screen.findByRole('option',{name:update.name})
  expect(request).toHaveBeenCalledWith('smart_apply',{version:1,session:'space',edit:update})
  fireEvent.click(button('移除智能文件夹'))
  fireEvent.click(button('确认移除'))
  await folders()
  expect(request).toHaveBeenCalledWith('smart_apply',{version:1,session:'space',edit:remove})
  expect(screen.queryByRole('option',{name:update.name})).toBeNull()
  expect(query.value).toBe(update.query)
})

it('blocks a stale form, preserves the draft, and reloads the read-only list', async () => {
  let canEdit=true
  request.mockImplementation(async name => {
    if(name==='smart_current')return {...first,canEdit}
    if(name==='search_read')return results(0)
  })
  render(<SearchPage {...props}/>)
  fireEvent.change(await folders(),{target:{value:saved.id}})
  fireEvent.click(button('编辑智能文件夹'))
  const field=screen.getByLabelText('文件夹名称') as HTMLInputElement
  fireEvent.change(field,{target:{value:'待检查'}})
  canEdit=false
  act(()=>{window.dispatchEvent(new Event('folderweave-smart'))})
  expect(field.value).toBe('待检查')
  expect((button('保存') as HTMLButtonElement).disabled).toBe(true)
  fireEvent.click(button('重新读取'))
  await screen.findByText('只读')
  expect(screen.queryByRole('button',{name:'保存为智能文件夹'})).toBeNull()
  expect(request.mock.calls.some(([name])=>name==='smart_apply')).toBe(false)
})

it('never submits a smart folder name while the IME is composing', async () => {
  request.mockImplementation(async name => name==='smart_current' ? first : results(0))
  render(<SearchPage {...props}/>)
  fireEvent.change(await folders(),{target:{value:saved.id}})
  fireEvent.click(button('编辑智能文件夹'))
  const input=screen.getByLabelText('文件夹名称')
  fireEvent.compositionStart(input)
  fireEvent.change(input,{target:{value:'候选'}})
  fireEvent.keyDown(input,{key:'Enter',isComposing:true})
  fireEvent.submit(input.closest('form')!)
  expect(request.mock.calls.some(([name])=>name==='smart_apply')).toBe(false)
  fireEvent.compositionEnd(input)
  fireEvent.keyDown(input,{key:'Escape'})
  await folders()
})

it('preserves repeated, excluded and quoted attributes when a single graphical filter changes', async () => {
  request.mockImplementation(async name => name==='smart_current' ? first : results(0))
  render(<SearchPage {...props}/>)
  await folders()
  const input=screen.getByRole('searchbox') as HTMLInputElement
  const query='交付 attr:"负责人=李 明" attr:标签=乙 !attr:状态=过期 tag:合同'
  fireEvent.change(input,{target:{value:query}})
  fireEvent.click(button('筛选'))
  fireEvent.change(screen.getByLabelText('自定义属性 2'),{target:{value:'标签=甲 组'}})
  fireEvent.click(button('排除'))
  fireEvent.change(screen.getByLabelText('自定义属性'),{target:{value:'状态=作废'}})
  expect(input.value).toBe('交付 attr:"负责人=李 明" attr:"标签=甲 组" !attr:状态=作废 tag:合同')
})

it('refreshes only the expired result tab and reruns the query before the user locates again', async () => {
  const onRefresh=vi.fn()
  const onLocate=vi.fn()
  const current={...root,cursor:'fresh'}
  request.mockImplementation(async (name,args) => {
    if(name==='smart_current')return first
    if(name==='search_read')return results(1)
    if(name==='layout_restore') {
      if((args as {cursor:string}).cursor==='cursor')throw {code:'STALE_REVISION'}
      return current
    }
    if(name==='folder_navigate')return current
  })
  const app=render(<SearchPage {...props} onRefresh={onRefresh} onLocate={onLocate}/>)
  fireEvent.change(await folders(),{target:{value:saved.id}})
  fireEvent.click(await screen.findByText('0.txt'))
  fireEvent.click(await screen.findByRole('button',{name:'刷新目录'}))
  await waitFor(()=>expect(onRefresh).toHaveBeenCalledWith(current,'cursor'))
  expect(request).toHaveBeenCalledWith('folder_navigate',{session:'space',cursor:'cursor',action:'refresh',entry:undefined})
  app.rerender(<SearchPage {...props} pages={[current]} active={current} onRefresh={onRefresh} onLocate={onLocate}/>)
  await screen.findByText('搜索结果 1')
  expect((screen.getByRole('searchbox') as HTMLInputElement).value).toBe(saved.query)
  expect(onLocate).not.toHaveBeenCalled()
  fireEvent.click(await screen.findByText('0.txt'))
  await waitFor(()=>expect(onLocate).toHaveBeenCalledWith({...current,locatedName:'0.txt'}))
  expect(request.mock.calls.some(([name])=>name==='search_control')).toBe(false)
})
