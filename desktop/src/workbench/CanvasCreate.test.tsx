// @vitest-environment jsdom
import { act, cleanup, fireEvent, screen, waitFor } from '@testing-library/react'
import { afterEach, expect, it, vi } from 'vitest'
import { click, fixture, send } from './canvasFixture'

vi.mock('@tauri-apps/api/core', () => ({ invoke: vi.fn() }))
afterEach(() => { cleanup(); send.mockReset() })
const calls = (name: string) => send.mock.calls.filter(([cmd]) => cmd === 'hub_' + name)
const root = () => document.querySelector<HTMLElement>('[data-canvas-node-key="folder:f1"]')!
const button = (name: string) => screen.getByRole('button', {name}) as HTMLButtonElement
const input = () => screen.getByRole('textbox', {name:'名称'}) as HTMLInputElement
const filename = (name: string) => fireEvent.change(input(), {target:{value:name}})
const choose = (kind: string) => fireEvent.change(screen.getByRole('combobox',{name:'创建类型'}), {target:{value:kind}})

async function setup(mode: 'manage' | 'organize' | 'readOnly' = 'manage') {
  const { mount } = fixture()
  const original = send.getMockImplementation()!
  const flags = { conflict:'',fail:'',applyError:'',bad:'',status:'completed',reverse:false }
  send.mockImplementation(async (cmd,args) => {
    const { query,folderId,relPath } = args as {query:{action:string; create?:{name:string;kind:string};destination?:{relPath:string[]}};
      folderId:string;relPath:string[]}
    if (cmd === 'hub_transfer_preview') {
      if (flags.fail) throw {code:flags.fail,message:'/private/secret'}
      const {kind,name:base} = query.create ?? {kind:'docx',name:'报价单'}
      const name = kind === 'folder' || base.toLowerCase().endsWith('.'+kind) ? base : base+'.'+kind
      const destination = {projectId:'p',folderId:flags.bad === 'root'?'f2':'f1',relPath:[...(query.destination?.relPath ?? []),name]}
      return { operation:'create',batchId:'batch',action:query.action,previewId:'proof',rebindings:[],
        reverse:query.action === 'undo' || (query.action === 'resume' && flags.reverse),canApply:!flags.conflict,
        items:[{name,source:flags.bad === 'source'?destination:null,destination,createKind:flags.bad === 'kind'?'csv':kind,
          crossVolume:false,size:101,completed:false,conflict:flags.conflict || null}] }
    }
    if (cmd === 'hub_transfer_history') return [{batchId:'batch',action:'create',count:1,createdAt:1000,status:flags.status,reverse:flags.reverse}]
    if (cmd === 'hub_transfer_apply') {
      if (flags.applyError) throw {code:flags.applyError,message:'/private/secret'}
      return {...await original('hub_state_read',{}) as object,revision:2}
    }
    if (cmd === 'hub_project_folder_entries' && folderId === 'f1') {
      const entries = relPath.length ? [] : [{kind:'folder',name:'内部',relPath:['内部'],ext:'',modifiedAt:null,sizeBytes:null,childCount:0}]
      return {folderId,relPath,entries,totalCount:entries.length,truncated:false}
    }
    if (cmd === 'hub_target_resolve') {
      const result = await original(cmd,args)
      const selector = (query as unknown as {selector:{relPath:string[]}}).selector
      return {...result as object, relPath:selector.relPath}
    }
    return original(cmd,args)
  })
  await mount(mode)
  return flags
}

it.each(['folder','docx','xlsx','md','csv','txt'])('加号预演 %s，先展示最终名称、目标与勾选确认，才可写一次', async kind => {
  await setup()
  await act(async () => { click('新建到 f1') })
  expect(screen.getByRole('combobox',{name:'创建类型'}).querySelectorAll('option')).toHaveLength(6)
  choose(kind)
  filename(kind === 'docx'?'归档.DOCX':'归档')
  expect(calls('transfer_preview')).toHaveLength(0)
  click('预演新建')
  const ack = await screen.findByLabelText(/我已了解 APFS/)
  expect(calls('target_resolve')[0]![1]).toMatchObject({query:{kind:'folder',folderId:'f1',selector:{by:'entry',relPath:[]}}})
  expect(calls('transfer_preview')[0]![1]).toEqual({version:1,session:'session',query:{
    action:'create',spaceId:'s',expectedRevision:1,create:{kind,name:kind === 'docx'?'归档.DOCX':'归档'},
    destination:{projectId:'p',folderId:'f1',catalogRevision:'c1',relPath:[]},
  }})
  expect(document.querySelector('.hub-transfer li')?.textContent).toContain('f1/归档' + (kind === 'folder' ? '' : kind === 'docx' ? '.DOCX' : '.'+kind))
  expect(calls('transfer_apply')).toHaveLength(0)
  expect(button('确认新建 1 项').disabled).toBe(true)
  fireEvent.click(ack)
  await act(async () => { click('确认新建 1 项') })
  expect(calls('transfer_apply')).toHaveLength(1)
  expect(calls('transfer_apply')[0]![1]).toMatchObject({previewId:'proof',confirmed:true,guard:{spaceId:'s',expectedRevision:1,operationId:expect.any(String)}})
  expect(calls('project_folder_create_item')).toHaveLength(0)
  expect(calls('project_canvas_meta_save')).toHaveLength(0)
})

it('拉子目录端点创建且取消不写入，处理中的取消不复活', async () => {
  await setup()
  const handle = button('新建到 内部')
  const point = (name:string,x:number) => fireEvent(handle,new MouseEvent(name,{bubbles:true,cancelable:true,clientX:x,clientY:50,buttons:1}))
  point('pointerdown',20)
  point('pointermove',90)
  expect(screen.getByText(/松开.*新建/)).toBeTruthy()
  await act(async () => { point('pointerup',90) })
  filename('新建草稿')
  click('预演新建')
  await screen.findByLabelText(/我已了解 APFS/)
  expect(calls('transfer_preview')[0]![1]).toMatchObject({query:{destination:{relPath:['内部']}}})
  click('取消文件操作')
  expect(calls('transfer_apply')).toHaveLength(0)
  expect(calls('project_canvas_meta_save')).toHaveLength(0)
})

it('右键的六种真实类型与主题分开，非法名称和同名都不能确认，改动输入废弃旧预演', async () => {
  const flags = await setup()
  fireEvent.contextMenu(root())
  fireEvent.mouseEnter(screen.getByRole('menuitem',{name:/^新建/}))
  expect(screen.getByRole('menuitem',{name:'新建主题'})).toBeTruthy()
  await act(async () => { fireEvent.click(screen.getByRole('menuitem',{name:/DOCX/})) })
  for (const name of ['.git','../合同','合同 ','aux','归'.repeat(85)]) {
    filename(name)
    expect(button('预演新建').disabled).toBe(true)
  }
  flags.conflict = 'TARGET_EXISTS'
  filename('合同')
  click('预演新建')
  await screen.findByText(/目标同名占用/)
  expect(button('确认新建 1 项').disabled).toBe(true)
  flags.conflict = ''
  filename('报价单')
  expect(screen.queryByText('确认新建 1 项')).toBeNull()
  click('预演新建')
  fireEvent.click(await screen.findByLabelText(/我已了解 APFS/))
  choose('txt')
  expect(screen.queryByText('确认新建 1 项')).toBeNull()
  expect(calls('transfer_apply')).toHaveLength(0)
})

it.each(['organize','readOnly'] as const)('%s 没有创建原件手柄，不能绕过原件门禁', async mode => {
  await setup(mode)
  expect(screen.queryByRole('button',{name:/新建到/})).toBeNull()
  expect(calls('transfer_preview')).toHaveLength(0)
})

it.each(['ACCESS_DENIED','STALE_REVISION','RESCAN_REQUIRED'])('%s 预演失败只留下输入，不复用原目录或重试写入', async code => {
  const flags = await setup()
  flags.fail = code
  await act(async () => { click('新建到 内部') })
  filename('手填名称')
  await act(async () => { click('预演新建') })
  const page = document.querySelector('.hub-transfer')!
  expect(page.querySelector('[role=alert]')?.textContent).toMatch(code === 'ACCESS_DENIED' ? /无权访问/ : /已变化/)
  expect(page.textContent).not.toMatch(/内部|private|secret/)
  expect(input().value).toBe('手填名称')
  expect(button('预演新建').disabled).toBe(true)
  expect(calls('transfer_apply')).toHaveLength(0)
  expect(calls('project_canvas_meta_save')).toHaveLength(0)
})

it.each(['root','source','kind'])('拒绝创建回执的异常 %s，不能借错误回执创建其他项目', async bad => {
  const flags = await setup()
  flags.bad = bad
  await act(async () => { click('新建到 f1') })
  filename('归档')
  await act(async () => { click('预演新建') })
  expect(screen.getByText(/无法核对预演内容/)).toBeTruthy()
  expect(screen.queryByText('确认新建 1 项')).toBeNull()
  expect(calls('transfer_apply')).toHaveLength(0)
})

it.each(['撤权','取消'])('%s 后子目录预演迟到，不能恢复目录和确认入口', async action => {
  await setup()
  let resume!: () => void
  const hold = new Promise<void>(resolve => { resume = resolve })
  const original = send.getMockImplementation()!
  send.mockImplementation(async (cmd,args) => {
    if (cmd === 'hub_transfer_preview') await hold
    return original(cmd,args)
  })
  await act(async () => { click('新建到 内部') })
  filename('手填名称')
  click('预演新建')
  await waitFor(() => expect(calls('transfer_preview')).toHaveLength(1))
  if (action === '撤权') await act(async () => { window.dispatchEvent(new Event('folderweave-hub-roots-changed')) })
  else click('取消文件操作')
  await act(async () => { resume() })
  expect(screen.queryByText('确认新建 1 项')).toBeNull()
  if (action === '撤权') {
    expect(input().value).toBe('手填名称')
    expect(button('预演新建').disabled).toBe(true)
    expect(document.querySelector('.hub-transfer')?.textContent).not.toContain('内部')
  } else expect(document.querySelector('.hub-transfer')).toBeNull()
  expect(calls('transfer_apply')).toHaveLength(0)
})

it('新建后原件变化阻止撤销，重做也必须明确重新确认', async () => {
  const flags = await setup()
  const mod = /Mac/i.test(navigator.platform) ? { metaKey: true } : { ctrlKey: true }
  flags.conflict = 'SOURCE_CHANGED'
  fireEvent.keyDown(window, { ...mod, key: 'z' })
  await screen.findByText(/原件或恢复位置已变化/)
  expect(button('确认撤销新建 1 项').disabled).toBe(true)
  expect(screen.getByText(/收回到恢复位置 ·/)).toBeTruthy()
  click('取消文件操作')
  flags.conflict = ''
  flags.status = 'undone'
  fireEvent.keyDown(window, { ...mod, shiftKey: true, key: 'Z' })
  await screen.findByLabelText(/我已了解 APFS/)
  expect(button('确认重做新建 1 项').disabled).toBe(true)
  expect(calls('transfer_preview')[1]?.[1]).toMatchObject({ query: { action: 'redo', batchId: 'batch' } })
  expect(calls('transfer_apply')).toHaveLength(0)
})

it('新建确认中断，手动预演恢复，不自动重放', async () => {
  const flags = await setup()
  flags.applyError = 'TRANSFER_PENDING'
  flags.status = 'pending'
  await act(async () => { click('新建到 f1') })
  choose('docx')
  filename('报价单')
  click('预演新建')
  fireEvent.click(await screen.findByLabelText(/我已了解 APFS/))
  await act(async () => { click('确认新建 1 项') })
  expect(screen.getByText(/文件操作未完成/)).toBeTruthy()
  expect(calls('transfer_preview')).toHaveLength(1)
  await act(async () => { click('预演继续') })
  expect(button('确认继续新建 1 项').disabled).toBe(true)
  expect(calls('transfer_preview')[1]?.[1]).toMatchObject({ query: { action: 'resume', batchId: 'batch' } })
  expect(calls('transfer_apply')).toHaveLength(1)
})
