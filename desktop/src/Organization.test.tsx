// @vitest-environment jsdom
import { cleanup, fireEvent, render, screen } from '@testing-library/react'
import { afterEach, expect, test, vi } from 'vitest'
import { invoke } from '@tauri-apps/api/core'
import { Organization } from './Organization'
import fixture from '../../tests/organization-v1.json'

vi.mock('@tauri-apps/api/core', () => ({ invoke: vi.fn() }))
afterEach(() => { cleanup(); vi.resetAllMocks() })
const props = { session: 's1', cursor: 'a', language: 'zh' as const, onClose: vi.fn(),
  onSaved: vi.fn(), onExpired: vi.fn(), onDirty: vi.fn(), onSavingChange: vi.fn() }
const view = { version: 1, revision: 'example', ownerRevision: 'owner', primary: '江湾', canSave: true, storage: 'project',
  projectId: null, details: fixture.details, parentId: null, roots: [], choices: [] }

test('saves the project contract and keeps the draft after a conflict', async () => {
  vi.mocked(invoke).mockResolvedValueOnce(view).mockRejectedValueOnce({code: 'STORAGE_CHANGED'})
  render(<Organization {...props} />)
  fireEvent.click(await screen.findByRole('button', {name:'创建项目'}))
  expect((await screen.findByRole('alert')).textContent).toMatch(/变化/)
  expect(invoke).toHaveBeenLastCalledWith('organization_save',{session:'s1',cursor:'a',edit:fixture})
  expect((screen.getByLabelText('项目名称') as HTMLInputElement).value).toBe('江湾设计')
  expect(props.onSaved).not.toHaveBeenCalled()
})

test('preserves the offline link and draft when remapping with the system picker', async () => {
  const original = {...view, projectId:'project', roots:[{id:'existing',label:'资料',cursor:null}]}
  const choice = {cursor:'b',label:'新资料',projectId:null,parentId:null,details:null}
  const current = {...original,revision:'new',choices:[choice]}
  const details = {...fixture.details, name:'项目草稿'}
  vi.mocked(invoke).mockResolvedValueOnce(original).mockResolvedValueOnce(current)
    .mockResolvedValueOnce({...current, details, revision:'saved'})
  const pick = vi.fn().mockResolvedValue(undefined)
  render(<Organization {...props} onPickFolder={pick} />)
  fireEvent.change(await screen.findByLabelText('项目名称'), {target:{value:details.name}})
  fireEvent.click(screen.getByRole('button',{name:'重新定位 1'}))
  await screen.findByRole('option',{name:'新资料'})
  fireEvent.click(screen.getByRole('button',{name:'保存更改'}))
  await vi.waitFor(() => expect(props.onSaved).toHaveBeenCalled())
  expect(invoke).toHaveBeenLastCalledWith('organization_save',{session:'s1',cursor:'a',
    edit:{...fixture,revision:'new',details,roots:[{id:'existing',cursor:'b'}]}})
  expect(props.onDirty).toHaveBeenLastCalledWith(false)
})

test('links an existing tab using the returned selection and keeps explicit inheritance independent of status', async () => {
  const choice = { cursor:'b', label:'图纸', projectId:'parent', parentId:null, details:{
    ...fixture.details,kind:'装修',status:'archived',fields:[{name:'城市',value:'棉城'}],
  }}
  const current = {...view,choices:[choice]}
  vi.mocked(invoke).mockResolvedValueOnce(current).mockResolvedValueOnce(current)
  const pick = vi.fn().mockResolvedValue({cursor:'b'})
  render(<Organization {...props} onPickFolder={pick} />)
  fireEvent.click(await screen.findByRole('button',{name:'添加文件夹'}))
  expect((await screen.findByLabelText('关联目录 1') as HTMLSelectElement).value).toBe('b')
  fireEvent.change(screen.getByLabelText('上级项目'),{target:{value:'parent'}})
  fireEvent.click(screen.getByRole('button',{name:'补充缺少的字段'}))
  expect((screen.getByLabelText('字段值 2') as HTMLInputElement).value).toBe('棉城')
  expect((screen.getByLabelText('项目状态') as HTMLSelectElement).value).toBe('paused')
  expect((screen.getByLabelText('项目类型') as HTMLInputElement).value).toBe('建筑')
  fireEvent.click(screen.getByRole('button',{name:'拆为独立项目'}))
  expect((screen.getByLabelText('上级项目') as HTMLSelectElement).value).toBe('')
  expect((screen.getByLabelText('字段值 2') as HTMLInputElement).value).toBe('棉城')
})

test('an unsupported view cannot open an editor and a read-only retry cannot save', async () => {
  vi.mocked(invoke).mockResolvedValueOnce({...view,version:2}).mockResolvedValueOnce({...view,canSave:false})
  render(<Organization {...props}/>)
  await screen.findByRole('alert')
  expect(screen.queryByLabelText('项目名称')).toBeNull()
  fireEvent.click(screen.getByRole('button',{name:'重试'}))
  const name = await screen.findByLabelText('项目名称')
  expect(name.matches(':disabled')).toBe(true)
  expect(screen.queryByRole('button',{name:'创建项目'})).toBeNull()
  expect(invoke).toHaveBeenCalledTimes(2)
})

test('reordering and recoloring a stage leaves the selected phase and lifecycle unchanged', async () => {
  vi.mocked(invoke).mockResolvedValueOnce(view).mockRejectedValueOnce({code:'READ_ONLY'})
  render(<Organization {...props} generation="write-token"/>)
  fireEvent.click(await screen.findByRole('button',{name:'上移 2'}))
  fireEvent.change(screen.getByLabelText('阶段颜色 1'),{target:{value:'#123456'}})
  fireEvent.click(screen.getByRole('button',{name:'创建项目'}))
  await screen.findByRole('alert')
  const stages = [{name:'审图',color:'#123456'},fixture.details.stages[0]]
  expect(invoke).toHaveBeenLastCalledWith('organization_save',{session:'s1',cursor:'a',generation:'write-token',
    edit:{...fixture,details:{...fixture.details,stages}}})
})
