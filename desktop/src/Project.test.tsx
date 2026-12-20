// @vitest-environment jsdom
import { act, cleanup, fireEvent, render, screen } from '@testing-library/react'
import { afterEach, expect, it, vi } from 'vitest'
import { invoke } from '@tauri-apps/api/core'
import desktop from '../../tests/desktop-v1.json'
import project from '../../tests/project-v1.json'
import { App } from './App'
import { Project } from './Project'

vi.mock('@tauri-apps/api/core', () => ({ invoke: vi.fn() }))
const request = vi.mocked(invoke)
const connect = async () => ({ protocol: 1 as const, version: '0.1.0-alpha.1', capabilities: ['workspace', 'folder', 'project'] })
const { empty, saved } = project

afterEach(() => { cleanup(); request.mockReset(); localStorage.clear() })

it('browses and cancels without writes, explicitly saves a trimmed topic and reopens it', async () => {
  request.mockResolvedValueOnce(desktop.workspace).mockResolvedValueOnce(desktop.repository)
    .mockResolvedValueOnce({ ...empty, storage: 'private' }).mockResolvedValueOnce(saved)
    .mockResolvedValueOnce(undefined).mockResolvedValueOnce({ ...desktop.repository, cursor: 'reopened' })
    .mockResolvedValueOnce(saved)
  render(<App language="zh" connect={connect} />)
  fireEvent.click(await screen.findByText('打开文件夹'))
  const create = await screen.findByRole('button', { name: '新建主题' })
  expect(request).toHaveBeenLastCalledWith('project_current', { session: 's1', cursor: 'git1' })
  fireEvent.click(create)
  const topic = screen.getByLabelText('主题名称')
  expect(document.activeElement).toBe(topic)
  fireEvent.change(topic, { target: { value: '取消的主题' } })
  fireEvent.keyDown(topic, { key: 'Escape' })
  expect(document.activeElement?.textContent).toBe('新建主题')
  expect(screen.getByText('主题未保存')).toBeDefined()
  expect(request.mock.calls.map(([command]) => command)).toEqual(['workspace_current', 'folder_pick', 'project_current'])
  fireEvent.click(screen.getByRole('button', { name: '新建主题' }))
  expect(screen.getByText('本机私有存储')).toBeDefined()
  expect(screen.queryByRole('checkbox', { name: '仅保存在本机' })).toBeNull()
  fireEvent.change(screen.getByLabelText('主题名称'), { target: { value: ' 首个主题　' } })
  fireEvent.click(screen.getByRole('button', { name: '保存主题' }))
  await screen.findByText('首个主题')
  expect(request).toHaveBeenLastCalledWith('project_save', { session: 's1', cursor: 'git1', topic: '首个主题', storage: 'private' })
  fireEvent.click(screen.getByText('返回工作台'))
  fireEvent.click(await screen.findByText('打开文件夹'))
  await screen.findByText('首个主题')
  expect(request).toHaveBeenLastCalledWith('project_current', { session: 's1', cursor: 'reopened' })
})

it('keeps the draft on write failure and submits only a valid topic outside IME composition', async () => {
  const value = '𝄞'.repeat(80)
  request.mockResolvedValueOnce(desktop.workspace).mockResolvedValueOnce(desktop.folder)
    .mockResolvedValueOnce(empty).mockRejectedValueOnce({ code: 'STORAGE_ERROR', detail: '/private/example' })
    .mockResolvedValueOnce(empty)
    .mockResolvedValueOnce({ ...saved, storage: 'project', project: { ...saved.project, topic: value } })
  render(<App language="en" connect={connect} />)
  fireEvent.click(await screen.findByText('Open folder'))
  fireEvent.click(await screen.findByRole('button', { name: 'New topic' }))
  expect(screen.getByText('.folderweave in this folder')).toBeDefined()
  const topic = screen.getByLabelText('Topic name') as HTMLInputElement
  const save = screen.getByRole('button', { name: 'Save topic' })
  for (const value of ['　 ', 'A\t', '\uD800', '𝄞'.repeat(81)]) {
    fireEvent.change(topic, { target: { value } })
    fireEvent.click(save)
    expect(screen.getByRole('alert').textContent).toContain('1 to 80')
    expect(request).toHaveBeenCalledTimes(3)
  }
  fireEvent.change(topic, { target: { value } })
  fireEvent.compositionStart(topic)
  fireEvent.submit(topic.form!)
  expect(request).toHaveBeenCalledTimes(3)
  fireEvent.compositionEnd(topic)
  fireEvent.click(save)
  expect((await screen.findByRole('alert')).textContent).toBe('Could not save the topic. Reload the project and try again.')
  expect(topic.value).toBe(value)
  expect(request).toHaveBeenLastCalledWith('project_save', { session: 's1', cursor: 'p', topic: value, storage: 'project' })
  fireEvent.click(screen.getByRole('button', { name: 'Reload project' }))
  await screen.findByText('.folderweave in this folder')
  fireEvent.click(save)
  await screen.findByText(value)
})

it('requires another explicit save after the storage location changes', async () => {
  request.mockResolvedValueOnce(desktop.workspace).mockResolvedValueOnce(desktop.folder)
    .mockResolvedValueOnce(empty).mockRejectedValueOnce({ code: 'STORAGE_CHANGED' })
    .mockResolvedValueOnce({ ...empty, storage: 'private' }).mockResolvedValueOnce(saved)
  render(<App language="zh" connect={connect} />)
  fireEvent.click(await screen.findByText('打开文件夹'))
  fireEvent.click(await screen.findByRole('button', { name: '新建主题' }))
  const topic = screen.getByLabelText('主题名称') as HTMLInputElement
  fireEvent.change(topic, { target: { value: '首个主题' } })
  fireEvent.click(screen.getByRole('button', { name: '保存主题' }))
  expect((await screen.findByRole('alert')).textContent).toContain('保存位置已变化')
  fireEvent.click(screen.getByRole('button', { name: '保存主题' }))
  expect(request).toHaveBeenCalledTimes(4)
  fireEvent.click(screen.getByRole('button', { name: '重新读取项目' }))
  await screen.findByText('本机私有存储')
  expect(request).toHaveBeenLastCalledWith('project_current', { session: 's1', cursor: 'p' })
  expect(topic.value).toBe('首个主题')
  fireEvent.click(screen.getByRole('button', { name: '保存主题' }))
  await screen.findByText('首个主题')
  expect(request).toHaveBeenLastCalledWith('project_save', { session: 's1', cursor: 'p', topic: '首个主题', storage: 'private' })
})

it('saves an ordinary folder privately on explicit opt-in and preserves the choice across failed reads', async () => {
  request.mockResolvedValueOnce(desktop.workspace).mockResolvedValueOnce(desktop.folder)
    .mockResolvedValueOnce(empty).mockRejectedValueOnce({ code: 'STORAGE_ERROR' })
    .mockRejectedValueOnce({ code: 'ACCESS_DENIED' }).mockResolvedValueOnce(empty).mockResolvedValueOnce(saved)
  render(<App language="en" connect={connect} />)
  fireEvent.click(await screen.findByText('Open folder'))
  fireEvent.click(await screen.findByRole('button', { name: 'New topic' }))
  const privateOnly = screen.getByRole('checkbox', { name: 'Save on this device only' }) as HTMLInputElement
  expect(privateOnly.checked).toBe(false)
  fireEvent.click(privateOnly)
  expect(screen.getByText('Private storage on this device')).toBeDefined()
  fireEvent.click(privateOnly)
  expect(screen.getByText('.folderweave in this folder')).toBeDefined()
  fireEvent.click(privateOnly)
  const topic = screen.getByLabelText('Topic name') as HTMLInputElement
  fireEvent.change(topic, { target: { value: '首个主题' } })
  const save = screen.getByRole('button', { name: 'Save topic' })
  fireEvent.click(save)
  await screen.findByRole('alert')
  const saveParams = { session: 's1', cursor: 'p', topic: '首个主题', storage: 'project', privateOnly: true }
  expect(request).toHaveBeenLastCalledWith('project_save', saveParams)
  fireEvent.click(screen.getByRole('button', { name: 'Reload project' }))
  expect((await screen.findByRole('alert')).textContent).toContain('Access denied')
  fireEvent.click(screen.getByRole('button', { name: 'Reload project' }))
  await screen.findByText('Private storage on this device')
  expect((screen.getByRole('checkbox', { name: 'Save on this device only' }) as HTMLInputElement).checked).toBe(true)
  expect(topic.value).toBe('首个主题')
  expect(request).toHaveBeenLastCalledWith('project_current', { session: 's1', cursor: 'p' })
  fireEvent.click(save)
  await screen.findByText('首个主题')
  expect(request).toHaveBeenLastCalledWith('project_save', saveParams)
})

it.each([
  ['READ_ONLY', '此文件夹当前为只读'],
  ['ACCESS_DENIED', '没有访问权限'],
  ['IDENTITY_CHANGED', '无法确认目录身份'],
])('preserves the draft and rechecks project state after %s', async (code, message) => {
  request.mockResolvedValueOnce(desktop.workspace).mockResolvedValueOnce(desktop.repository)
    .mockResolvedValueOnce({ ...empty, storage: 'private' }).mockRejectedValueOnce({ code })
    .mockResolvedValueOnce({ ...empty, storage: 'private' }).mockResolvedValueOnce(saved)
  render(<App language="zh" connect={connect} />)
  fireEvent.click(await screen.findByText('打开文件夹'))
  fireEvent.click(await screen.findByRole('button', { name: '新建主题' }))
  const topic = screen.getByLabelText('主题名称') as HTMLInputElement
  fireEvent.change(topic, { target: { value: '首个主题' } })
  fireEvent.click(screen.getByRole('button', { name: '保存主题' }))
  expect((await screen.findByRole('alert')).textContent).toContain(message)
  fireEvent.click(screen.getByRole('button', { name: '重新读取项目' }))
  await screen.findByText('本机私有存储')
  const save = screen.getByRole('button', { name: '保存主题' })
  expect(topic.value).toBe('首个主题')
  expect(request).toHaveBeenLastCalledWith('project_current', { session: 's1', cursor: 'git1' })
  fireEvent.click(save)
  await screen.findByText('首个主题')
})

it.each([project.newer, { ...saved, project: { ...saved.project, formatVersion: 2 } }])(
  'keeps browsing when the project uses a newer format', async newer => {
    request.mockResolvedValueOnce(desktop.workspace).mockResolvedValueOnce(desktop.repository)
    if ('code' in newer) request.mockRejectedValueOnce(newer)
    else request.mockResolvedValueOnce(newer)
    render(<App language="zh" connect={connect} />)
    fireEvent.click(await screen.findByText('打开文件夹'))
    expect((await screen.findByRole('alert')).textContent).toContain('较新版本')
    expect(screen.getByText('feature/docs')).toBeDefined()
    expect(screen.queryByRole('button', { name: '新建主题' })).toBeNull()
    expect(request).toHaveBeenCalledTimes(3)
  },
)

it('offers a read retry and keeps the directory available in a read-only workspace', async () => {
  request.mockResolvedValueOnce({ ...desktop.workspace, mode: 'readOnly' }).mockResolvedValueOnce(desktop.folder)
    .mockRejectedValueOnce({ code: 'STORAGE_ERROR' }).mockResolvedValueOnce({ ...empty, canSave: false })
  render(<App language="zh" connect={connect} />)
  fireEvent.click(await screen.findByText('打开文件夹'))
  expect((await screen.findByRole('alert')).textContent).toContain('无法读取项目信息')
  fireEvent.click(screen.getByRole('button', { name: '重新读取项目' }))
  await screen.findByText('此文件夹当前无法保存主题')
  expect(screen.getByText('合同')).toBeDefined()
  expect(screen.queryByRole('button', { name: '新建主题' })).toBeNull()
  expect(request.mock.calls.map(([command]) => command)).toEqual(['workspace_current', 'folder_pick', 'project_current', 'project_current'])
})

it('does not request project data from hosts without the project capability', async () => {
  request.mockResolvedValueOnce(desktop.workspace).mockResolvedValueOnce(desktop.folder)
  const oldHost = async () => ({ ...await connect(), capabilities: ['workspace', 'folder'] })
  render(<App language="zh" connect={oldHost} />)
  fireEvent.click(await screen.findByText('打开文件夹'))
  await screen.findByText('合同')
  expect(screen.queryByRole('region', { name: '主题' })).toBeNull()
  expect(request.mock.calls.map(([command]) => command)).toEqual(['workspace_current', 'folder_pick'])
})

it('submits once and keeps the draft available by holding folder and workspace navigation during the save', async () => {
  let fail!: (reason: unknown) => void
  const pending = new Promise((_, reject) => { fail = reject })
  request.mockResolvedValueOnce(desktop.workspace).mockResolvedValueOnce(desktop.folder)
    .mockResolvedValueOnce(empty).mockReturnValueOnce(pending)
    .mockResolvedValueOnce({ ...desktop.folder, cursor: 'sub', breadcrumbs: ['文档', '合同'], entries: [] })
    .mockResolvedValueOnce({ ...desktop.folder, cursor: 'root' }).mockResolvedValueOnce(empty)
  render(<App language="zh" connect={connect} />)
  fireEvent.click(await screen.findByText('打开文件夹'))
  fireEvent.click(await screen.findByRole('button', { name: '新建主题' }))
  fireEvent.change(screen.getByLabelText('主题名称'), { target: { value: '已离开的草稿' } })
  const submit = screen.getByRole('button', { name: '保存主题' })
  fireEvent.click(submit)
  fireEvent.click(submit)
  expect(screen.getByText('正在保存主题…')).toBeDefined()
  expect(request).toHaveBeenCalledTimes(4)
  fireEvent.click(screen.getByText('合同'))
  fireEvent.click(screen.getByText('返回工作台'))
  fireEvent.click(screen.getByRole('button', { name: '工作室' }))
  expect(screen.queryByText('新建工作空间')).toBeNull()
  expect(request).toHaveBeenCalledTimes(4)
  await act(async () => { fail({code: 'STORAGE_ERROR'}) })
  expect((await screen.findByRole('alert')).textContent).toContain('无法保存主题')
  expect((screen.getByLabelText('主题名称') as HTMLInputElement).value).toBe('已离开的草稿')
  fireEvent.click(screen.getByText('合同'))
  await screen.findByText('此文件夹为空')
  expect(screen.queryByRole('region', { name: '主题' })).toBeNull()
  fireEvent.click(screen.getByRole('button', { name: '上一级' }))
  fireEvent.click(await screen.findByRole('button', { name: '新建主题' }))
  expect((screen.getByLabelText('主题名称') as HTMLInputElement).value).toBe('')
  expect(request).toHaveBeenCalledTimes(7)
})

it('ignores a stale project read after the user navigates to a child folder', async () => {
  let fail!: (reason: unknown) => void
  const pending = new Promise((_, reject) => { fail = reject })
  request.mockResolvedValueOnce(desktop.workspace).mockResolvedValueOnce(desktop.folder).mockReturnValueOnce(pending)
    .mockResolvedValueOnce({ ...desktop.folder, cursor: 'sub', breadcrumbs: ['文档', '合同'], entries: [] })
  render(<App language="zh" connect={connect} />)
  fireEvent.click(await screen.findByText('打开文件夹'))
  await screen.findByText('正在读取项目…')
  fireEvent.click(screen.getByText('合同'))
  await screen.findByText('此文件夹为空')
  await act(async () => { fail(desktop.expired) })
  expect(screen.getByText('此文件夹为空')).toBeDefined()
  expect(request).toHaveBeenCalledTimes(4)
})

it.each(['STALE_PAGE', 'VOLUME_OFFLINE'])('selects the retained draft for copying after %s', async code => {
  request.mockResolvedValueOnce(desktop.workspace).mockResolvedValueOnce(desktop.folder)
    .mockResolvedValueOnce(empty).mockRejectedValueOnce({ code })
  render(<App language="zh" connect={connect} />)
  fireEvent.click(await screen.findByText('打开文件夹'))
  fireEvent.click(await screen.findByRole('button', { name: '新建主题' }))
  const name = screen.getByLabelText('主题名称') as HTMLInputElement
  fireEvent.change(name, { target: { value: '待复制的主题' } })
  const save = screen.getByRole('button', { name: '保存主题' })
  save.focus()
  fireEvent.click(save)
  expect((await screen.findByRole('alert')).textContent).toContain('请先复制主题名称，再重新打开文件夹')
  expect(document.activeElement).toBe(name)
  expect(name.value.slice(name.selectionStart!, name.selectionEnd!)).toBe('待复制的主题')
  fireEvent.click(save)
  expect(request).toHaveBeenCalledTimes(4)
})

it('does not suggest copying a topic when the directory is stale before editing begins', async () => {
  request.mockResolvedValueOnce(desktop.workspace).mockResolvedValueOnce(desktop.folder)
    .mockRejectedValueOnce({ code: 'STALE_PAGE' })
  render(<App language="zh" connect={connect} />)
  fireEvent.click(await screen.findByText('打开文件夹'))
  expect((await screen.findByRole('alert')).textContent).toBe('当前目录已变化，请刷新目录')
})


it('clears the storage error when a migration rollback reloads an existing project', async () => {
  request.mockRejectedValueOnce({ code: 'STORAGE_CHANGED' }).mockResolvedValueOnce(saved)
  const props = { session: 's1', cursor: 'p', language: 'zh' as const, browsing: false, saving: false,
    onSavingChange: vi.fn(), onExpired: vi.fn() }
  const project = render(<Project {...props} epoch={0} />)
  expect((await screen.findByRole('alert')).textContent).toContain('保存位置已变化')
  project.rerender(<Project {...props} epoch={1} />)
  expect(await screen.findByText(saved.project.topic)).toBeDefined()
  expect(screen.queryByRole('alert')).toBeNull()
  expect(request.mock.calls.map(([command]) => command)).toEqual(['project_current', 'project_current'])
})
