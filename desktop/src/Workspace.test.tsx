// @vitest-environment jsdom
import { cleanup, fireEvent, render, screen, waitFor } from '@testing-library/react'
import { afterEach, expect, it, vi } from 'vitest'
import { invoke } from '@tauri-apps/api/core'
import fixture from '../../tests/desktop-v1.json'
import { App } from './App'

vi.mock('@tauri-apps/api/core', () => ({ invoke: vi.fn() }))
const request = vi.mocked(invoke)
const connect = async () => ({ protocol: 1 as const, version: '0.1.0-alpha.1', capabilities: ['sample', 'workspace'] })
const initial = fixture.workspace
const second = { session: 's2', activeId: 'b', mode: 'organize', spaces: [...initial.spaces, { id: 'b', name: '论文' }] }

afterEach(() => { cleanup(); request.mockReset(); localStorage.clear() })

it('creates a workspace, rotates the active session and drops old sample edits', async () => {
  request.mockResolvedValueOnce(initial).mockResolvedValueOnce(second)
  render(<App language="zh" connect={connect} />)
  fireEvent.click(await screen.findByText('体验示例'))
  fireEvent.change(screen.getByRole('textbox'), { target: { value: '来自工作室' } })
  fireEvent.click(screen.getByText('工作室'))
  fireEvent.click(screen.getByText('新建工作空间'))
  fireEvent.change(screen.getByLabelText('空间名称'), { target: { value: ' 论文 ' } })
  fireEvent.click(screen.getByText('创建并切换'))
  expect(await screen.findByText('论文')).toBeDefined()
  expect(request).toHaveBeenLastCalledWith('workspace_create', {session: 's1', name: '论文'})
  expect(screen.queryByDisplayValue('来自工作室')).toBeNull()
  expect(screen.getByText('体验示例')).toBeDefined()
})

const folders = async () => ({ ...await connect(), capabilities: ['sample','workspace','folder'] })
const page = fixture.folder

it('opens through a picker, navigates by ID only, closes and reports cancellation', async () => {
  request.mockResolvedValueOnce(initial).mockResolvedValueOnce(page)
    .mockResolvedValueOnce({ ...page, cursor: 'q', breadcrumbs: ['文档','合同'], entries: [], hasNext: false })
    .mockResolvedValueOnce(undefined).mockResolvedValueOnce(null)
  render(<App language="zh" connect={folders} />)
  fireEvent.click(await screen.findByText('打开文件夹'))
  fireEvent.click(await screen.findByText('合同'))
  expect(await screen.findByText('此文件夹为空')).toBeDefined()
  expect(request).toHaveBeenLastCalledWith('folder_navigate', {session:'s1',cursor:'p',action:'enter',entry:'f'})
  fireEvent.click(screen.getByText('返回工作台'))
  await screen.findByText('打开文件夹')
  fireEvent.keyDown(window, { key: 'o', metaKey: true })
  expect(await screen.findByText('已取消选择')).toBeDefined()
  expect(request).toHaveBeenLastCalledWith('folder_pick', { session: 's1' })
})

it('clears stale names after a mode change or an offline volume', async () => {
  request.mockResolvedValueOnce(initial).mockResolvedValueOnce(page)
    .mockResolvedValueOnce({ ...initial, mode:'readOnly', session:'s2' })
    .mockResolvedValueOnce(page).mockRejectedValueOnce(fixture.offline).mockResolvedValueOnce(undefined)
  render(<App language="zh" connect={folders} />)
  fireEvent.click(await screen.findByText('打开文件夹'))
  await screen.findByText('合同')
  fireEvent.click(screen.getByText('工作室'))
  fireEvent.click(screen.getByText('完全只读'))
  fireEvent.click(await screen.findByText('打开文件夹'))
  await screen.findByText('合同')
  fireEvent.click(screen.getByText('下一页'))
  expect((await screen.findByRole('alert')).textContent).toContain('已断开')
  expect(screen.queryByText('合同')).toBeNull()
})

it('switches workspace and reloads the authorized view on an expired selection', async () => {
  request.mockResolvedValueOnce(second).mockResolvedValueOnce(initial)
    .mockRejectedValueOnce(fixture.expired).mockResolvedValueOnce(second)
  render(<App language="zh" connect={folders} />)
  fireEvent.click(await screen.findByText('论文'))
  fireEvent.click(screen.getByText('工作室'))
  await screen.findByText('体验示例')
  await screen.findByTitle('工作室')
  expect(request).toHaveBeenCalledWith('workspace_switch', {session:'s2',id:'a'})
  fireEvent.click(screen.getByText('打开文件夹'))
  expect(await screen.findByText('论文')).toBeDefined()
  expect(screen.queryByText('工作室')).toBeNull()
})

it('keeps keyboard focus within the active area and avoids submitting IME candidates', async () => {
  request.mockResolvedValueOnce(initial).mockResolvedValueOnce(second).mockResolvedValueOnce(page)
  render(<App language="zh" connect={folders} />)
  fireEvent.click(await screen.findByText('工作室'))
  const create = screen.getByText('新建工作空间')
  create.focus()
  fireEvent.keyDown(create, { key: 'ArrowDown' })
  expect(document.activeElement?.textContent).toBe('资料整理')
  fireEvent.click(create)
  const name = screen.getByLabelText('空间名称')
  fireEvent.change(name, { target: { value: '论文' } })
  fireEvent.compositionStart(name)
  fireEvent.submit(name.closest('form')!)
  expect(request).toHaveBeenCalledTimes(1)
  fireEvent.compositionEnd(name)
  fireEvent.click(screen.getByText('创建并切换'))
  await screen.findByText('论文')
  expect(document.activeElement?.textContent).toBe('论文')
  fireEvent.click(screen.getByText('打开文件夹'))
  const row = await screen.findByText('合同')
  await waitFor(() => expect(document.activeElement).toBe(row.closest('.folder-list')))
  fireEvent.keyDown(document.activeElement!, { key: 'ArrowDown' })
  expect(document.activeElement?.textContent).toContain('合同')
})

it('distinguishes the built-in label from a custom English workspace name', async () => {
  const builtin = {id: 'a', name: '默认工作空间'}
  request.mockResolvedValueOnce({...initial, spaces: [builtin]}).mockResolvedValueOnce({
    ...second, spaces: [builtin, {id: 'b', name: 'Default workspace'}],
  })
  render(<App language="en" connect={connect} />)
  fireEvent.click(await screen.findByText('Default workspace'))
  fireEvent.click(screen.getByText('New workspace'))
  fireEvent.change(screen.getByLabelText('Workspace name'), { target: { value: 'Default workspace' } })
  fireEvent.click(screen.getByText('Create and switch'))
  await screen.findByText('Explore sample')
  await screen.findByRole('button', { name:'Default workspace', expanded:false })
  fireEvent.click(screen.getByText('Default workspace'))
  expect(screen.getByText('Default workspace (1)')).toBeDefined()
})

it('returns focus on cancel and selects the visible path for keyboard copy', async () => {
  request.mockResolvedValueOnce(initial).mockResolvedValueOnce(page)
  render(<App language="zh" connect={folders} />)
  fireEvent.click(await screen.findByText('工作室'))
  fireEvent.click(screen.getByText('新建工作空间'))
  fireEvent.click(screen.getByText('取消'))
  expect(document.activeElement?.textContent).toBe('新建工作空间')
  fireEvent.keyDown(document.activeElement!, {key:'Escape'})
  fireEvent.click(screen.getByText('打开文件夹'))
  const path = await screen.findByLabelText('当前目录') as HTMLInputElement
  path.focus()
  expect(path.value.slice(path.selectionStart!,path.selectionEnd!)).toBe('文档')
})

it('displays read-only Git changes and requests the filtered listing from the host', async () => {
  const repo = fixture.repository
  request.mockResolvedValueOnce(initial).mockResolvedValueOnce(repo)
    .mockResolvedValueOnce({...repo, git: {...repo.git, showIgnored: true},
      entries: [...repo.entries, {id:'i',name:'ignored.tmp',kind:'file',size:9,gitStatus:'ignored'}]})
  render(<App language="zh" connect={folders} />)
  fireEvent.click(await screen.findByText('打开文件夹'))
  await screen.findByText('feature/docs')
  expect(screen.getByText('已修改')).toBeDefined()
  expect(screen.queryByText('ignored')).toBeNull()
  fireEvent.click(screen.getByText('显示忽略项'))
  await screen.findByText('已忽略')
  expect(request).toHaveBeenLastCalledWith('folder_navigate', {session:'s1',cursor:'git1',action:'showIgnored',entry:undefined})
  expect(screen.getByText('隐藏忽略项')).toBeDefined()
})

it('keeps browsing after a cancelled or mismatched worktree authorization and retries with only a cursor', async () => {
  const repo = fixture.repository
  const linked = {...repo, git: {...repo.git, kind:'unavailable',branch:null,canAuthorize:true}}
  request.mockResolvedValueOnce(initial).mockResolvedValueOnce(linked).mockResolvedValueOnce(null)
    .mockRejectedValueOnce({code:'REPOSITORY_MISMATCH'})
    .mockResolvedValueOnce({...repo,git:{...repo.git,kind:'worktree'}})
  render(<App language="zh" connect={folders} />)
  fireEvent.click(await screen.findByText('打开文件夹'))
  fireEvent.click(await screen.findByText('选择主仓库'))
  await screen.findByText('已取消选择')
  fireEvent.click(screen.getByText('选择主仓库'))
  await screen.findByText('主仓库不匹配或无法读取，请重新选择')
  fireEvent.click(screen.getByText('选择主仓库'))
  await screen.findByText('feature/docs')
  expect(request).toHaveBeenLastCalledWith('folder_pick', {session:'s1',worktreeCursor:'git1'})
})

it('authorizes original file management only on explicit mode selection',async()=>{
  request.mockResolvedValueOnce(initial).mockResolvedValueOnce({...initial,session:'s2',mode:'manage'})
  render(<App language="zh" connect={async()=>({...await connect(),capabilities:['sample','workspace','rename']})}/>)
  fireEvent.click(await screen.findByText('工作室'))
  expect(request).not.toHaveBeenCalledWith('workspace_mode',expect.anything())
  fireEvent.click(screen.getByRole('button',{name:'完整管理'}))
  await waitFor(()=>expect(request).toHaveBeenCalledWith('workspace_mode',{session:'s1',mode:'manage'}))
  expect(await screen.findByText('完整管理')).toBeDefined()
})
