// @vitest-environment jsdom
import { cleanup, fireEvent, render, screen, waitFor } from '@testing-library/react'
import { afterEach, expect, it, vi } from 'vitest'
import { invoke } from '@tauri-apps/api/core'
import fixture from '../../tests/rename-v1.json'
import { RenamePage } from './RenamePage'

vi.mock('@tauri-apps/api/core',()=>({invoke:vi.fn()}))
const request=vi.mocked(invoke)
const props={session:'s',cursor:'root',tabId:'a',manage:true,language:'zh' as const,onBusy:vi.fn(),onDirty:vi.fn(),onExpired:vi.fn(),onChanged:vi.fn(),onClose:vi.fn()}
function start(fail=false,manage=true,supported=true,requiresRiskAck=false){
  request.mockImplementation(async name=>{
    if(name==='file_review')return {version:1,items:[{id:'f',kind:'file',available:true,state:'present',path:fixture.preview.from}]}
    if(name==='rename_history')return {...fixture.history,operations:fixture.history.operations.map(op=>({...op,canUndo:supported}))}
    if(name==='rename_preview')return {...fixture.preview,executionSupported:supported,requiresRiskAck,preSnapshotRequired:true}
    if(name==='rename_undo_preview')return {...fixture.preview,executionSupported:supported,requiresRiskAck,preSnapshotRequired:false,token:'undo',undoOf:'op-1',from:fixture.preview.to,to:fixture.preview.from}
    if(name==='rename_execute'){
      if(fail)throw {code:'ALREADY_EXISTS'}
      return {...fixture.history.operations[0],preSnapshotId:'snap-pre-1'}
    }
  })
  render(<RenamePage {...props} manage={manage}/>)
}
afterEach(()=>{cleanup();vi.resetAllMocks()})
async function preview(){
  fireEvent.click(await screen.findByRole('button',{name:'资料 / 合同.txt'}))
  fireEvent.change(screen.getByLabelText('新文件名'),{target:{value:'签署稿.txt'}})
  fireEvent.click(screen.getByRole('button',{name:'预演改名'}))
  return screen.findByRole('button',{name:'确认改名'})
}
it('sends a record ID for preflight and only the issued token when confirmed',async()=>{
  start()
  const commit=await preview()
  expect(request).toHaveBeenCalledWith('rename_preview',{version:1,session:'s',cursor:'root',recordId:'f',newName:'签署稿.txt'})
  expect(request.mock.calls.some(([cmd])=>cmd==='rename_execute')).toBe(false)
  fireEvent.click(commit)
  await waitFor(()=>expect(props.onChanged).toHaveBeenCalledOnce())
  expect(request).toHaveBeenCalledWith('rename_execute',{version:1,session:'s',cursor:'root',token:'plan-1',confirmed:true,acknowledgeRisk:false})
  await screen.findByText('改名完成（已自动创建受保护快照留底）')
})
it('requires explicit APFS risk checkbox before enabling confirm on macOS (Plan B)',async()=>{
  start(false,true,true,true)
  const commit=await preview() as HTMLButtonElement
  expect(commit.disabled).toBe(true)
  expect(screen.getByText(/受保护的 C04 内容快照留底/)).toBeDefined()
  expect(screen.getByText(/无法在改名瞬间原子阻断/)).toBeDefined()
  const ackBox=screen.getByRole('checkbox') as HTMLInputElement
  expect(ackBox.checked).toBe(false)
  fireEvent.click(ackBox)
  expect(commit.disabled).toBe(false)
  fireEvent.click(commit)
  await waitFor(()=>expect(props.onChanged).toHaveBeenCalledOnce())
  expect(request).toHaveBeenCalledWith('rename_execute',{version:1,session:'s',cursor:'root',token:'plan-1',confirmed:true,acknowledgeRisk:true})
  await screen.findByText('改名完成（已自动创建受保护快照留底）')
})
it('previews undo separately and does not replay after collision',async()=>{
  start(true)
  fireEvent.click(await screen.findByRole('button',{name:'预演撤销'}))
  fireEvent.click(await screen.findByRole('button',{name:'确认撤销'}))
  expect((await screen.findByRole('alert')).textContent).toContain('目标已存在')
  expect(screen.queryByRole('button',{name:'确认撤销'})).toBeNull()
  expect(request.mock.calls.filter(([name])=>name==='rename_execute')).toHaveLength(1)
})
it('drops a preview on foreign project change',async()=>{
  start()
  await preview()
  fireEvent(window,new CustomEvent('folderweave-change',{detail:{tabId:'b',kind:'project'}}))
  expect(screen.queryByRole('button',{name:'确认改名'})).toBeNull()
  expect(await screen.findByRole('alert')).toBeDefined()
})
it('exposes no execute or undo in organize mode',async()=>{
  start(false,false)
  await screen.findByText(/请先.*完整管理/)
  expect(screen.queryByRole('button',{name:'预演撤销'})).toBeNull()
  expect(screen.queryByLabelText('新文件名')).toBeNull()
})

it('blocks IME submit and limits unsupported hosts to a read-only impact preview',async()=>{
  start(false,true,false)
  fireEvent.click(await screen.findByRole('button',{name:'资料 / 合同.txt'}))
  const input=screen.getByLabelText('新文件名')
  fireEvent.compositionStart(input)
  fireEvent.change(input,{target:{value:'签署稿.txt'}})
  fireEvent.submit(input.closest('form')!)
  expect(request.mock.calls.some(([cmd])=>cmd==='rename_preview')).toBe(false)
  fireEvent.compositionEnd(input)
  fireEvent.submit(input.closest('form')!)
  await screen.findByText(/1 个版本组.*1 个定稿/)
  await screen.findByText(/仅供预演/)
  expect(screen.queryByRole('button',{name:'确认改名'})).toBeNull()
  expect(request.mock.calls.some(([cmd])=>cmd==='rename_execute')).toBe(false)
})
