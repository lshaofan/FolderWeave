// @vitest-environment jsdom
import { act, cleanup, fireEvent, render, screen, waitFor } from '@testing-library/react'
import { afterEach, expect, it, vi } from 'vitest'
import { invoke } from '@tauri-apps/api/core'
import fixture from '../../tests/desktop-v1.json'
import { App } from './App'

vi.mock('@tauri-apps/api/core', () => ({ invoke: vi.fn() }))
const request = vi.mocked(invoke)
const connect = async () => ({ protocol: 1 as const, version: '0.1.0-alpha.1',
  capabilities: ['workspace', 'folder', 'layout', 'project', 'sharing', 'organization', 'spaceFile','catalog','metadata'] })
afterEach(() => { cleanup(); request.mockReset(); localStorage.clear() })

function start(pick: boolean, state = 'local', shell = false, first?: Promise<null>) {
  const page = { ...fixture.folder, tabId: 'p1', layoutKey: 'l1' }
  request.mockImplementation(async cmd => {
    switch (cmd) {
      case 'workspace_current': return fixture.workspace
      case 'space_file_pending':
        if (first) { const pending = first; first = undefined; return pending }
        if (!shell) return null
        shell = false
        return {id:'doc',roots:[{id:'missing',label:'移动硬盘',page:null,linkedTo:null,layout:null},
          {id:'docs',label:'文档',page,linkedTo:'missing',layout:null}]}
      case 'window_initial': return null
      case 'folder_pick': return pick ? page : null
      case 'catalog_read': return {revision:'1',records:[]}
      case 'metadata_current': return {data:null,projects:[]}
      case 'layout_current': return { revision: '0', layout: null }
      case 'project_current': return { storage: 'project', project: null, canSave: true }
      case 'sharing_status': return { state, editor: null, generation: null }
      case 'organization_current': return { version: 1, ownerRevision: 'a'.repeat(64), revision: 'a'.repeat(64), primary: '文档',
        storage: 'project', projectId: null, canSave: true, roots: [], choices: [], parentId: null,
        details: { name: '', kind: '', number: '', status: 'notStarted', stage: null, fields: [], stages: [] } }
      default: throw new Error(cmd)
    }
  })
  render(<App language="zh" connect={connect} />)
}

it('opens a project editor only after an authorized folder was picked', async () => {
  start(true)
  fireEvent.click(await screen.findByText('新建项目'))
  await waitFor(() => expect(request).toHaveBeenCalledWith('organization_current', {session:'s1',cursor:'p'}))
  expect(request.mock.calls.some(([cmd]) => cmd.endsWith('_save'))).toBe(false)
})

it('keeps the workbench and does not create a project when the native panel is cancelled', async () => {
  start(false)
  fireEvent.click(await screen.findByText('新建项目'))
  await waitFor(() => expect(request).toHaveBeenCalledWith('folder_pick', {session:'s1'}))
  expect(screen.getByText('打开文件夹')).toBeTruthy()
  expect(request.mock.calls.some(([cmd]) => cmd.startsWith('organization_'))).toBe(false)
})

it('keeps an unverified volume read-only despite the older local project response', async () => {
  start(true,'unverified')
  fireEvent.click(await screen.findByText('打开已有项目'))
  await waitFor(() => expect(request).toHaveBeenCalledWith('sharing_status', {session:'s1',cursor:'p'}))
  expect((await screen.findByText('新建主题') as HTMLButtonElement).disabled).toBe(true)
})

it('receives a shell workspace on startup and lists missing roots without initializing a project', async () => {
  start(false,'local',true)
  expect(await screen.findByRole('button', {name:'重新连接 移动硬盘'})).toBeTruthy()
  fireEvent.click(screen.getByRole('button', {name:'返回'}))
  expect(await screen.findByRole('button', {name:'项目管理'})).toBeTruthy()
  expect(request.mock.calls.some(([cmd]) => cmd.endsWith('_save') || cmd === 'folder_pick')).toBe(false)
})

it('consumes a shell event arriving while the previous empty queue response is in flight', async () => {
  let resolve!: (value: null) => void
  start(false,'local',true,new Promise<null>(done => { resolve = done }))
  await waitFor(() => expect(request).toHaveBeenCalledWith('space_file_pending', {session:'s1'}))
  act(() => { window.dispatchEvent(new Event('folderweave-open')) })
  await act(async () => { resolve(null) })
  expect(await screen.findByRole('button', {name:'重新连接 移动硬盘'})).toBeTruthy()
})

it('opens the authorized catalog from the root and returns without creating a project',async()=>{
  start(true)
  fireEvent.click(await screen.findByText('打开文件夹'))
  fireEvent.click(await screen.findByRole('button',{name:'目录与属性'}))
  expect(await screen.findByText('保存主题或创建项目后可使用标签和属性。')).toBeTruthy()
  fireEvent.click(screen.getByRole('button',{name:'返回'}))
  await waitFor(()=>expect(request).toHaveBeenCalledWith('catalog_cancel',{session:'s1',cursor:'p'}))
  expect(request.mock.calls.some(([cmd])=>cmd.endsWith('_save'))).toBe(false)
})
