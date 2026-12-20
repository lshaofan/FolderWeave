// @vitest-environment jsdom
import { act, cleanup, fireEvent, render, screen, waitFor, within } from '@testing-library/react'
import { afterEach, expect, it, vi } from 'vitest'
import { invoke } from '@tauri-apps/api/core'
import { Graph } from './Graph'
import type { FolderPage } from './bridge/folder'
import wire from '../../tests/graph-edits-v1.json'
import fixtures from '../../tests/graph-v1.json'

vi.mock('@tauri-apps/api/core', () => ({invoke:vi.fn()}))
const host=vi.mocked(invoke)
const page:FolderPage={tabId:'a',cursor:'root',layoutKey:'project',breadcrumbs:['合成项目'],storageHint:'project',git:null,entries:[],page:0,hasNext:false}
const button=(name:string)=>screen.findByRole('button',{name})
afterEach(()=>{cleanup();host.mockReset();vi.restoreAllMocks();localStorage.clear()})
async function open(canSave=true,drawing=fixtures.saved) {
  const onDirty=vi.fn()
  host.mockImplementation(async name=>{
    if(name==='graph_current')return {...drawing,canSave}
    if(name==='graph_targets')return fixtures.targets
    if(name==='sharing_status')return {state:'local',editor:null,generation:null}
    if(name==='graph_apply')return fixtures.saved
    return null
  })
  const app=render(<Graph session="space" page={page} pages={[page]} canvas={{id:'review',name:'评审'}}
    language="zh" onDirty={onDirty} onBusy={vi.fn()} onExpired={vi.fn()} onRefresh={vi.fn()} onLocate={vi.fn()}/>)
  const topic=await button('交付资料')
  return {topic,board:app.container.querySelector('.fw-graph-board')!,onDirty}
}
function transfer(data:Record<string,string>,files:File[]=[]){
  return {types:Object.keys(data),files,items:[],getData:vi.fn((key:string)=>data[key]??'')}
}
function edits(){
  return host.mock.calls.filter(([n])=>n==='graph_apply').map(([,args])=>(args as {edit:unknown}).edit)
}
it('仅主动粘贴到主题时读取数据，经确认后把链接放到主题下，全程不请求网址',async()=>{
  const net=vi.spyOn(globalThis,'fetch')
  const {topic,onDirty}=await open()
  const data=transfer({'text/plain':'https://example.invalid/docs?q=1'})
  expect(data.getData).not.toHaveBeenCalled()
  fireEvent.paste(topic,{clipboardData:data})
  await button('添加到画布')
  expect(onDirty).toHaveBeenCalledWith(true)
  expect(edits()).toEqual([])
  fireEvent.click(await button('添加到画布'))
  await waitFor(()=>expect(edits()).toEqual([{op:'capture',format:'link',content:'https://example.invalid/docs?q=1',parent:'n1'}]))
  expect(net).not.toHaveBeenCalled()
})

it('空白拖放富文本时去除资源标签和脚本，直接保留可见内容，可取消',async()=>{
  const {board,onDirty}=await open()
  const data=transfer({'text/html':'<div>交付<br>说明<img src="https://example.invalid/track"><script>alert(0)</script></div>'})
  fireEvent.drop(board,{dataTransfer:data})
  const field=await screen.findByLabelText('内容') as HTMLTextAreaElement
  expect(field.value).toBe('交付\n说明')
  expect(document.querySelector('img')).toBeNull()
  fireEvent.keyDown(field,{key:'Escape'})
  expect(screen.queryByLabelText('内容')).toBeNull()
  expect(edits()).toEqual([])
  expect(onDirty).toHaveBeenLastCalledWith(false)
})

it('不扫描只读画布剪贴板，也不提交不支持的文件路径',async()=>{
  const {board}=await open(false)
  const data=transfer({'text/plain':'file:///tmp/a'})
  fireEvent.paste(board,{clipboardData:data})
  expect(data.getData).not.toHaveBeenCalled()
  expect(edits()).toEqual([])
})

it('图片按附件提交，文件仅将明确确认的宿主令牌作为引用',async()=>{
  const {board}=await open()
  const bytes='iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mP8/x8AAwMCAO+a/X8AAAAASUVORK5CYII='
  const png=new File([Uint8Array.from(atob(bytes),c=>c.charCodeAt(0))],'草图.png',{type:'image/png'})
  fireEvent.paste(board,{clipboardData:transfer({},[png])})
  fireEvent.load(await screen.findByRole('img',{name:'草图.png'}))
  fireEvent.click(await button('添加到画布'))
  await waitFor(()=>expect(edits()).toEqual([{op:'capture',format:'png',content:bytes}]))
  await waitFor(()=>expect(screen.queryByText('保存为图片附件')).toBeNull())
  fireEvent.drop(board,{dataTransfer:transfer({},[png])})
  const choice=await screen.findByLabelText('确认引用目标')
  expect((await button('添加到画布') as HTMLButtonElement).disabled).toBe(true)
  fireEvent.change(choice,{target:{value:'t1'}})
  fireEvent.click(await button('添加到画布'))
  await waitFor(()=>expect(edits()[1]).toEqual({op:'capture',format:'file',content:'t1'}))
})

it('授权更新撤销旧的候选令牌，保留草稿供重选，不重复提交',async()=>{
  const {board}=await open()
  fireEvent.drop(board,{dataTransfer:transfer({},[new File(['a'],'草图.png')])})
  const select=await screen.findByLabelText('确认引用目标')
  fireEvent.change(select,{target:{value:'t1'}})
  act(()=>{window.dispatchEvent(new CustomEvent('folderweave-change',{detail:{kind:'rules'}}))})
  const next=await screen.findByLabelText('确认引用目标') as HTMLSelectElement
  expect(next.value).toBe('')
  expect(edits()).toEqual([])
})

it('代码原文含缩进和换行保真，聚焦输入框时粘贴不再创建第二个节点',async()=>{
  const {topic}=await open()
  fireEvent.paste(topic,{clipboardData:transfer({'text/plain':wire.capture.content})})
  const field=await screen.findByLabelText('内容')
  const data=transfer({'text/plain':'another'})
  fireEvent.paste(field,{clipboardData:data})
  expect(data.getData).not.toHaveBeenCalled()
  fireEvent.click(await button('添加到画布'))
  await waitFor(()=>expect(edits()).toEqual([wire.capture]))
})

it('拖向真实目录需先选择操作，不得把复制或移动伪装成引用',async()=>{
  const drawing={...fixtures.saved,nodes:[...fixtures.saved.nodes,{id:'d',kind:'folderReference',label:'目录原件',state:'ready'}]}
  await open(true,drawing)
  const dir=await button('目录原件')
  const file=new File(['a'],'草图.png')
  fireEvent.drop(dir,{dataTransfer:transfer({},[file])})
  expect((await button('移动到目录') as HTMLButtonElement).disabled).toBe(true)
  expect((await button('复制到目录') as HTMLButtonElement).disabled).toBe(true)
  expect(edits()).toEqual([])
  fireEvent.click(await button('仅在画布引用'))
  await screen.findByLabelText('确认引用目标')
  fireEvent.click(await button('取消'))
  expect(edits()).toEqual([])
})

it('切回窗口重新验权，保留粘贴图片改成文件引用的选择',async()=>{
  const {board}=await open()
  const file=new File(['a'],'草图.png',{type:'image/png'})
  fireEvent.paste(board,{clipboardData:transfer({},[file])})
  const toggle=await screen.findByLabelText('保存为图片附件')
  fireEvent.click(toggle)
  await screen.findByLabelText('确认引用目标')
  fireEvent.blur(window)
  expect(screen.queryByLabelText('保存为图片附件')).toBeNull()
  fireEvent.focus(window)
  expect((await screen.findByLabelText('保存为图片附件') as HTMLInputElement).checked).toBe(false)
  await screen.findByLabelText('确认引用目标')
  expect(edits()).toEqual([])
})

it('空格反复切换预览、Esc 保留节点，支持用菜单向主题收集',async()=>{
  const {topic}=await open()
  fireEvent.click(topic)
  const pressed=()=>screen.getByRole('tab',{name:'预览'}).getAttribute('aria-selected')
  for(const key of ['Escape',' ']){
    fireEvent.keyDown(topic,{key:' '})
    await waitFor(()=>expect(pressed()).toBe('true'))
    fireEvent.keyDown(topic,{key})
    await waitFor(()=>expect(pressed()).toBe('false'))
    expect(topic.getAttribute('aria-pressed')).toBe('true')
  }
  fireEvent.click(await button('收集到画布'))
  fireEvent.click(within(screen.getByRole('region',{name:'收集到画布'})).getByRole('button',{name:'文件引用'}))
  await screen.findByLabelText('确认引用目标')
  fireEvent.click(await button('取消'))
  expect(edits()).toEqual([])
})

it('富文本优先保留强调、列表和非活动链接，舍弃脚本及其资源',async()=>{
  const {board}=await open()
  const data=transfer({'text/plain':'甲乙','text/html':'<ul><li><b>甲</b><a href="https://example.invalid/a">乙</a></li></ul>'})
  fireEvent.paste(board,{clipboardData:data})
  expect((await screen.findByLabelText('内容') as HTMLTextAreaElement).value).toBe('- **甲**[乙](https://example.invalid/a)')
  expect(document.querySelector('.fw-capture a')).toBeNull()
})

it('损坏和像素过大的图片不启用保存，加载失败回退到可取消的提示',async()=>{
  const {board}=await open()
  const bytes=Uint8Array.from(atob('iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mP8/x8AAwMCAO+a/X8AAAAASUVORK5CYII='),c=>c.charCodeAt(0))
  for(const oversized of [false,true]){
    if(oversized)bytes[16]=1
    fireEvent.paste(board,{clipboardData:transfer({},[new File([bytes],'损坏.png',{type:'image/png'})])})
    if(!oversized)fireEvent.error(await screen.findByRole('img'))
    await screen.findByText(/图片无法读取/)
    expect(screen.queryByRole('img')).toBeNull()
    expect((await button('添加到画布') as HTMLButtonElement).disabled).toBe(true)
    fireEvent.click(await button('取消'))
  }
  expect(edits()).toEqual([])
})

it('拖错到画布标题时阻止文件和链接的默认导航，且不读取内容',async()=>{
  await open()
  const header=document.querySelector('.fw-graph-header')!
  for(const type of ['Files','text/uri-list']){
    const data={types:[type],getData:vi.fn()}
    expect(fireEvent.drop(header,{dataTransfer:data})).toBe(false)
    expect(data.getData).not.toHaveBeenCalled()
  }
  expect(edits()).toEqual([])
})
