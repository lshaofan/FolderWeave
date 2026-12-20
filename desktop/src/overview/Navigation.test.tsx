// @vitest-environment jsdom
import { cleanup, fireEvent, render, screen, waitFor, within } from '@testing-library/react'
import { afterEach, expect, it, vi } from 'vitest'
import { invoke } from '@tauri-apps/api/core'
import { Overview } from '../Overview'
import workspace from '../../../tests/desktop-v1.json'
import fixture from '../../../tests/overview-v1.json'

vi.mock('@tauri-apps/api/core',()=>({invoke:vi.fn()}))
const host=vi.mocked(invoke)
afterEach(()=>{cleanup();host.mockReset();localStorage.clear()})
const page={...workspace.folder,entries:[],storageHint:'private' as const,tabId:'a',cursor:'root',layoutKey:'layout'}
const props={page,session:'s',language:'zh' as const,onBrowse:vi.fn(),onDirty:vi.fn(),onBusy:vi.fn(),onExpired:vi.fn()}
const button=(name:string)=>screen.findByRole('button',{name})
const records=[
  {id:'dir',kind:'folder',state:'present',path:['资料']},
  {id:'a',kind:'file',state:'present',path:['一号.txt'],size:19},
  {id:'b',kind:'file',state:'present',path:['二号.txt'],size:31},
  ...Array.from({length:105},(_,i)=>({id:'note'+i,kind:'file',state:'present',path:['资料','文件'+i+'.txt'],size:33})),
]
function mock(mode='mindMap'){
  const state={...fixture.saved,canvasId:null,remembered:mode}
  host.mockImplementation(async(name,args)=>{
    if(name==='catalog_read')return {revision:'r1',records}
    if(name==='overview_current')return state
    if(name==='overview_update')return {...state,remembered:(args as {edit:{view:string}}).edit.view}
    return null
  })
}
it('首次打开即在导图选中条目并固定详情，关闭后将焦点交回当前节点',async()=>{
  mock()
  render(<Overview {...props} directory={{links:true}}/>)
  const first=await button('一号.txt')
  fireEvent.click(first)
  const panel=within(await screen.findByRole('complementary',{name:'条目详情'}))
  fireEvent.click(panel.getByRole('button',{name:'固定条目'}))
  const second=await button('二号.txt')
  fireEvent.click(second)
  expect(panel.getByRole('heading').textContent).toContain('一号.txt')
  fireEvent.keyDown(panel.getByRole('button',{name:'关闭详情'}),{key:'Escape'})
  await waitFor(()=>expect(document.activeElement).toBe(second))
  expect(screen.queryByRole('complementary')).toBeNull()
  fireEvent.keyDown(second,{key:' ',code:'Space'})
  expect((await screen.findByRole('complementary')).textContent).toContain('二号.txt')
})

it('从画布定位深层记录，树展开祖先并翻到选中项，跨页切换后仍选中',async()=>{
  mock('tree')
  render(<Overview {...props} directory={{links:true,initial:{tabId:'a',recordId:'note98'}}}/>)
  const item=await button('文件98.txt')
  expect(item.getAttribute('aria-pressed')).toBe('true')
  await waitFor(()=>expect(document.activeElement).toBe(item))
  expect(screen.getAllByRole('listitem').length).toBeLessThanOrEqual(60)
  fireEvent.click(await button('详细列表'))
  const list=within(await screen.findByRole('region',{name:'详细列表'}))
  expect((await list.findByRole('button',{name:'文件98.txt'})).getAttribute('aria-pressed')).toBe('true')
  fireEvent.click(await button('文件树'))
  const tree=within(await screen.findByRole('region',{name:'文件树'}))
  expect((await tree.findByRole('button',{name:'文件98.txt'})).getAttribute('aria-pressed')).toBe('true')
})

it('目录导图只提供预览，方向键走树不自动占用窄窗',async()=>{
  mock()
  render(<Overview {...props} directory={{links:true}}/>)
  const first=await button('一号.txt')
  expect(screen.queryByText('节点编辑模式')).toBeNull()
  first.focus()
  fireEvent.keyDown(first,{key:'ArrowDown',code:'ArrowDown'})
  expect(screen.queryByRole('complementary')).toBeNull()
  fireEvent.click(await button('文件树'))
  const tree=within(await screen.findByRole('region',{name:'文件树'}))
  const entry=await tree.findByRole('button',{name:'一号.txt'})
  entry.focus()
  fireEvent.keyDown(entry,{key:'Home'})
  expect(screen.queryByRole('complementary')).toBeNull()
  expect(document.activeElement).not.toBe(entry)
  fireEvent.keyDown(document.activeElement!,{key:' ',code:'Space'})
  expect(await screen.findByRole('complementary')).toBeDefined()
})

it('导图多选后退出详情时定位到最后选中的节点',async()=>{
  mock()
  render(<Overview {...props} directory={{links:true}}/>)
  const files=(await screen.findAllByRole('button',{name:/号.txt$/}))
  const first=files[0]!,last=files[1]!
  fireEvent.click(first)
  fireEvent.click(last,{metaKey:true})
  expect(first.getAttribute('aria-pressed')).toBe('true')
  expect(last.getAttribute('aria-pressed')).toBe('true')
  fireEvent.keyDown(await button('关闭详情'),{key:'Escape'})
  await waitFor(()=>expect(document.activeElement).toBe(last))
})

it('文件树切换冲突保留原详情和选中项目，可重试',async()=>{
  mock()
  render(<Overview {...props} directory={{links:true}}/>)
  fireEvent.click(await button('一号.txt'))
  const tree=await button('在文件树中定位')
  const current={...fixture.saved,canvasId:null,remembered:'mindMap',revision:'r3'}
  host.mockImplementation(async(name,args)=>{
    if(name==='overview_current')return current
    if(name==='overview_update'){
      const edit=(args as {edit:{revision:string}}).edit
      if(edit.revision!==current.revision)throw {code:'STORAGE_CHANGED'}
      return {...current,remembered:'tree',revision:'r4'}
    }
    return null
  })
  fireEvent.click(tree)
  await screen.findByRole('alert')
  expect(screen.getByRole('complementary').textContent).toContain('一号.txt')
  fireEvent.click(await button('重新读取视图偏好'))
  await waitFor(()=>expect(screen.queryByRole('alert')).toBeNull())
  fireEvent.click(await button('在文件树中定位'))
  await screen.findByRole('region',{name:'文件树'})
  expect(host).toHaveBeenCalledWith('overview_update',expect.objectContaining({
    edit:expect.objectContaining({revision:'r3',view:'tree'}),
  }))
})
