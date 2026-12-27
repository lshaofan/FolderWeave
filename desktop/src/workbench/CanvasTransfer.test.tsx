// @vitest-environment jsdom
import { act, cleanup, fireEvent, screen, waitFor } from '@testing-library/react'
import { afterEach, expect, it, vi } from 'vitest'
import { fixture, click, send } from './canvasFixture'
import { transferRoots } from './transferRoots'

vi.mock('@tauri-apps/api/core', () => ({ invoke: vi.fn() }))
afterEach(() => { cleanup(); send.mockReset() })
const calls = (name: string) => send.mock.calls.filter(([cmd]) => cmd === 'hub_' + name)

async function setup(mode: 'manage' | 'organize' = 'manage', same = false) {
  const data = fixture()
  const original = send.getMockImplementation()!
  if (same) {
    const state = await original('hub_state_read', {}) as import('../bridge/hub').HubState
    for (const folder of state.projects[0]!.folders) {
      folder.name = '归档'
      folder.displayPath = '~/…/资料/归档'
    }
  }
  const flags = { revealError: '', reverse: false, conflict: '', error: '', status: 'completed', revoke: false, rebindings: [] as {projectId:string;previousFolderId:string;folderId:string}[] }
  send.mockImplementation(async (cmd, args) => {
    const { query } = args as {query: {action: string}}
    if (cmd === 'hub_project_folder_reveal') {
      if (flags.revealError) throw { code: flags.revealError }
      return
    }
    if (cmd === 'hub_transfer_history') return [{ batchId: 'b', count: 1, action: 'move', status: flags.status, createdAt: 2000, reverse: flags.reverse }]
    if (cmd === 'hub_transfer_preview') {
      const route = (folderId: string) => ({ projectId: 'p', folderId, relPath: ['合同.txt'] })
      return { rebindings: flags.rebindings, action: query.action, batchId: 'b', previewId: 'preview', canApply: !flags.conflict,
        operation: query.action === 'copy' ? 'copy' : 'move', reverse: query.action === 'undo' || flags.reverse,
        items: [{ name: '合同.txt', source: route('f1'), destination: route('f2'), size: 10, crossVolume: true,
          completed: false, conflict: flags.conflict || null }] }
    }
    if (cmd === 'hub_transfer_apply') {
      if (flags.revoke) window.dispatchEvent(new Event('folderweave-hub-roots-changed'))
      if (flags.error) throw { code: flags.error }
      return { ...await original('hub_state', {}) as object, revision: 2 }
    }
    return original(cmd, args)
  })
  const [file] = await data.mount(mode)
  const drop = async () => {
    const dest = document.querySelector('[data-canvas-node-key="folder:f2"]')!
    const dataTransfer = { setData: vi.fn(), effectAllowed: '', dropEffect: '' }
    fireEvent.dragStart(file!, { dataTransfer })
    fireEvent.dragOver(dest, { dataTransfer })
    await act(async () => {
      fireEvent.drop(dest, { dataTransfer })
      fireEvent.dragEnd(file!)
    })
  }
  return { drop, flags }
}

it('拖入真实目录必须先选择，取消或整理模式均不操作原件', async () => {
  const { drop } = await setup()
  await drop()
  expect(calls('project_item_move')).toHaveLength(0)
  click('预演复制')
  expect(await screen.findByText(/跨卷/)).toBeTruthy()
  expect(calls('transfer_preview')[0]?.[1]).toMatchObject({session:'session',query:{
    action:'copy',spaceId:'s',expectedRevision:1,
    sources:[{projectId:'p',folderId:'f1',relPath:['合同.txt'],catalogRevision:'c1'}],
    destination:{projectId:'p',folderId:'f2',relPath:[],catalogRevision:'c1'},
  }})
  click('取消文件操作')
  expect(calls('transfer_apply')).toHaveLength(0)
  cleanup()
  send.mockReset()
  await (await setup('organize')).drop()
  expect(calls('transfer_preview')).toHaveLength(0)
  expect(screen.queryByText('预演移动')).toBeNull()
})

it('预演冲突禁止确认，旧修订拒绝后不重放', async () => {
  const { drop, flags } = await setup()
  await drop()
  flags.conflict = 'TARGET_EXISTS'
  click('预演移动')
  expect((await screen.findByRole('button',{name:'确认移动 1 项'})).hasAttribute('disabled')).toBe(true)
  flags.conflict = ''
  flags.error = 'STALE_REVISION'
  click('预演移动')
  const ack = await screen.findByLabelText(/我已了解 APFS/)
  await waitFor(() => expect(ack.hasAttribute('disabled')).toBe(false))
  expect(screen.getByRole('button',{name:'确认移动 1 项'}).hasAttribute('disabled')).toBe(true)
  fireEvent.click(ack)
  expect(screen.getByRole('button',{name:'确认移动 1 项'}).hasAttribute('disabled')).toBe(false)
  await act(async () => { click('确认移动 1 项') })
  expect(calls('transfer_apply')[0]?.[1]).toMatchObject({ confirmed:true,previewId:'preview',
    guard:{spaceId:'s',expectedRevision:1,operationId:expect.any(String)} })
  expect(screen.queryByRole('button',{name:'确认移动 1 项'})).toBeNull()
  expect(screen.getByText(/重新预演/)).toBeTruthy()
  expect(calls('transfer_apply')).toHaveLength(1)
})

it('真实历史撤销、重做均重取当前预演并重置风险勾选，不直接写入', async () => {
  const { flags } = await setup()
  const mod = /Mac/i.test(navigator.platform) ? { metaKey: true } : { ctrlKey: true }
  fireEvent.keyDown(window, { ...mod, key: 'z', isComposing: true })
  expect(calls('transfer_history')).toHaveLength(0)
  fireEvent.keyDown(window, { ...mod, key: 'z' })
  expect(await screen.findByRole('button', { name: '确认撤销移动 1 项' })).toBeTruthy()
  expect(calls('transfer_preview')[0]?.[1]).toMatchObject({ query: { action: 'undo', batchId: 'b' } })
  expect(screen.getByText('f2/合同.txt', { exact: false }).parentElement?.textContent).toContain('来源')
  fireEvent.click(screen.getByLabelText(/我已了解 APFS/))
  fireEvent.keyDown(window, { key: 'Escape' })
  flags.status = 'undone'
  fireEvent.keyDown(window, { ...mod, shiftKey: true, key: 'Z' })
  expect((await screen.findByRole('button', { name: '确认重做移动 1 项' })).hasAttribute('disabled')).toBe(true)
  expect(calls('transfer_preview')[1]?.[1]).toMatchObject({ query: { action: 'redo', batchId: 'b' } })
  expect(calls('transfer_apply')).toHaveLength(0)
})

it('确认后原生先撤下目录再返回中断，记录允许显式重新预演继续，只有一次执行', async () => {
  const { drop, flags } = await setup()
  await drop()
  click('预演复制')
  fireEvent.click(await screen.findByLabelText(/我已了解 APFS/))
  flags.revoke = true
  flags.status = 'pending'
  flags.error = 'TRANSFER_PENDING'
  await act(async () => { click('确认复制 1 项') })
  const resume = await screen.findByRole('button', { name: '预演继续' })
  expect(screen.getByText(/文件操作未完成/)).toBeTruthy()
  fireEvent.click(resume)
  expect((await screen.findByRole('button', { name: '确认继续移动 1 项' })).hasAttribute('disabled')).toBe(true)
  expect(calls('transfer_preview')[1]?.[1]).toMatchObject({ query: { action: 'resume', batchId: 'b' } })
  expect(calls('transfer_apply')).toHaveLength(1)
})

it.each(['取消', '撤权'])('%s后在途预演迟到不显示或写入', async reason => {
  const { drop } = await setup()
  const original = send.getMockImplementation()!
  let release!: () => void
  const hold = new Promise<void>(r => { release = r })
  send.mockImplementation(async (cmd, args) => {
    if (cmd === 'hub_transfer_preview') await hold
    return original(cmd, args)
  })
  await drop()
  click('预演移动')
  await waitFor(() => expect(calls('transfer_preview')).toHaveLength(1))
  if (reason === '取消') click('取消文件操作')
  else await act(async () => { window.dispatchEvent(new Event('folderweave-hub-roots-changed')) })
  await act(async () => release())
  expect(screen.queryByText('确认移动 1 项')).toBeNull()
  expect(screen.queryByText('取消文件操作')).toBeNull()
  expect(calls('transfer_apply')).toHaveLength(0)
})

it('预演将目标替换为同名其他目录时不展示确认', async () => {
  const { drop } = await setup()
  const original = send.getMockImplementation()!
  send.mockImplementation(async (cmd, args) => {
    const result = await original(cmd, args)
    if (cmd === 'hub_transfer_preview') {
      const preview = result as {items: {destination: {folderId:string}}[]}
      preview.items[0]!.destination.folderId = 'f1'
    }
    return result
  })
  await drop()
  click('预演移动')
  expect(await screen.findByText(/无法核对预演内容/)).toBeTruthy()
  expect(screen.queryByText('确认移动 1 项')).toBeNull()
})

it('仅续做已重新授权的目录需要第二次勾选，回到记录再次预演不可沿用同意', async () => {
  const { flags } = await setup()
  flags.status = 'pending'
  flags.rebindings = [{projectId:'p',previousFolderId:'unlinked',folderId:'f2'}]
  click('文件操作记录')
  fireEvent.click(await screen.findByRole('button', { name: '预演继续' }))
  fireEvent.click(await screen.findByLabelText(/我已了解 APFS/))
  const button = () => screen.getByRole('button', { name: '确认继续移动 1 项' })
  expect(button().hasAttribute('disabled')).toBe(true)
  fireEvent.click(screen.getByLabelText(/同意使用重新授权的目录/))
  expect(button().hasAttribute('disabled')).toBe(false)
  click('返回记录')
  fireEvent.click(await screen.findByRole('button', { name: '预演继续' }))
  expect((await screen.findByLabelText(/同意使用重新授权的目录/) as HTMLInputElement).checked).toBe(false)
  expect(calls('transfer_apply')).toHaveLength(0)
})

it.each(['wrong-project','wrong-root','wrong-action'])('拒绝与续做预演不符的重授权 %s', async invalid => {
  const { flags } = await setup()
  flags.status = invalid === 'wrong-action' ? 'completed' : 'pending'
  flags.rebindings = [{ projectId: invalid === 'wrong-project' ? 'other' : 'p',
    previousFolderId: 'old', folderId: invalid === 'wrong-root' ? 'f3' : 'f1' }]
  click('文件操作记录')
  fireEvent.click(await screen.findByRole('button', { name: invalid === 'wrong-action' ? '预演撤销' : '预演继续' }))
  expect(await screen.findByText(/无法核对预演内容/)).toBeTruthy()
  expect(calls('transfer_apply')).toHaveLength(0)
})

it('主题仍为引用，文件菜单和键盘均不得把画布撤销误发成真实文件撤销', async () => {
  const data = fixture()
  data.meta().freeCards.push({ id: 'docs', kind: 'topic', title: '项目文档', color: '', content: '', x: 0, y: 0, createdAt: 1 })
  const [source] = await data.mount('manage')
  const topic = document.querySelector('[data-canvas-node-key="card:docs"]')!
  const dataTransfer = { setData: vi.fn(), effectAllowed: '', dropEffect: '' }
  fireEvent.dragStart(source!, { dataTransfer })
  fireEvent.dragOver(topic, { dataTransfer })
  expect(dataTransfer.dropEffect).toBe('link')
  expect(document.querySelector('.hub-file-drag')?.textContent).toBe('引用 → 项目文档')
  await act(async () => {
    fireEvent.drop(topic, { dataTransfer })
    fireEvent.dragEnd(source!)
  })
  expect(data.meta().freeCards.at(-1)?.kind).toBe('reference')
  const mod = /Mac/i.test(navigator.platform) ? { metaKey: true } : { ctrlKey: true }
  await act(async () => { fireEvent.keyDown(window, { ...mod, key: 'z' }) })
  expect(data.meta().freeCards).toHaveLength(1)
  await act(async () => { fireEvent.keyDown(window, { ...mod, key: 'Z', shiftKey: true }) })
  expect(data.meta().freeCards.at(-1)?.kind).toBe('reference')
  expect(calls('transfer_history')).toHaveLength(0)
  expect(calls('transfer_apply')).toHaveLength(0)
})

it('多选同名来源按顺序取证并整批预演，禁止跳过同名项单件直移', async () => {
  const data = fixture()
  const base = send.getMockImplementation()!
  const state = await base('hub_state_read', {}) as import('../bridge/hub').HubState
  state.projects[0]!.folders.push({ ...state.projects[0]!.folders[0]!, name:'f3', id:'f3', displayPath:'/f3' })
  let release!: () => void
  const hold = new Promise<void>(r => { release = r })
  send.mockImplementation(async (cmd, args) => {
    if (cmd === 'hub_target_resolve' && calls('target_resolve').length === 1) await hold
    if (cmd === 'hub_transfer_preview') throw { code: 'SOURCE_CHANGED' }
    return base(cmd, args)
  })
  const [a,b] = await data.mount('manage')
  fireEvent.click(a!, { metaKey:true })
  fireEvent.click(b!, { metaKey:true })
  const dest = document.querySelector('[data-canvas-node-key="folder:f3"]')!
  const dataTransfer = { setData: vi.fn(), effectAllowed: '', dropEffect: '' }
  fireEvent.dragStart(a!, { dataTransfer })
  fireEvent.dragOver(dest, { dataTransfer })
  fireEvent.drop(dest, { dataTransfer })
  fireEvent.dragEnd(a!)
  click('预演移动')
  expect(calls('target_resolve')).toHaveLength(1)
  expect(calls('transfer_preview')).toHaveLength(0)
  await act(async () => release())
  expect(calls('target_resolve').map(([,args]) => (args as { query:{folderId:string} }).query.folderId)).toEqual(['f1','f2','f3'])
  expect(calls('transfer_preview')[0]?.[1]).toMatchObject({query:{sources:[
    {folderId:'f1',relPath:['合同.txt'],catalogRevision:'c1'}, {folderId:'f2',relPath:['合同.txt'],catalogRevision:'c1'},
  ], destination:{folderId:'f3',relPath:[]}}})
  expect(calls('project_item_move')).toHaveLength(0)
  expect(calls('transfer_apply')).toHaveLength(0)
})

it('不兼容的备份在设置页持久说明授权和收件冲突', async () => {
  const { mount } = fixture()
  const original = send.getMockImplementation()!
  const state = await original('hub_state_read', {}) as import('../bridge/hub').HubState
  state.backups.push({ id: 'old', filename: 'old', sizeBytes: 100, createdAt: 1 })
  send.mockImplementation(async (cmd, args) => {
    if (cmd === 'hub_backup_restore') throw { code: 'TRANSFER_RESTORE_CONFLICT' }
    return original(cmd, args)
  })
  await mount('manage')
  click('设置')
  click('数据与备份')
  click('恢复…')
  await act(async () => { click('确认恢复') })
  expect(document.querySelector('.hub-alert-danger')?.textContent).toContain('文件操作记录冲突')
  const message = document.querySelector('.hub-alert-danger')?.textContent
  expect(message).toMatch(/文件操作记录.*继续.*回收站.*恢复/)
  expect(message).toMatch(/原项目.*重新授权.*原目录/)
  expect(message).toContain('兼容的备份')
  expect(screen.getByText('确认恢复')).toBeTruthy()
  expect(screen.queryByText('已从所选备份恢复本地数据。')).toBeNull()
})

it('同名脱敏根在选择和预演中区分，定位拒绝时禁止确认', async () => {
  const { drop, flags } = await setup('manage', true)
  await drop()
  const page = () => screen.getByRole('region', { name: '操作原件' })
  expect(page().textContent).toContain('#f1')
  expect(page().textContent).toContain('#f2')
  click('预演移动')
  const confirm = await screen.findByRole('button', { name: '确认移动 1 项' })
  fireEvent.click(screen.getByLabelText(/我已了解 APFS/))
  expect(confirm.hasAttribute('disabled')).toBe(true)
  await act(async () => { click('定位目录 #f1') })
  expect(calls('project_folder_reveal')[0]?.[1]).toMatchObject({ projectId:'p',folderId:'f1',relPath:[],action:'reveal' })
  expect(confirm.hasAttribute('disabled')).toBe(true)
  flags.revealError = 'ACCESS_DENIED'
  await act(async () => { click('定位目录 #f2') })
  expect(screen.queryByRole('button', { name: '确认移动 1 项' })).toBeNull()
  expect(calls('transfer_apply')).toHaveLength(0)
})

it('同名根重授继续撤销时标明方向，定位核实两个根后才能执行', async () => {
  const { flags } = await setup('manage', true)
  flags.status = 'pending'
  flags.reverse = true
  flags.rebindings = [{projectId:'p',previousFolderId:'old',folderId:'f2'}]
  click('文件操作记录')
  fireEvent.click(await screen.findByRole('button', { name: '预演继续' }))
  const confirm = await screen.findByRole('button', { name: '确认继续撤销移动 1 项' })
  expect(screen.getByText(/来源 ·/).textContent).toContain('#f2')
  expect(screen.getByText(/去向 ·/).textContent).toContain('#f1')
  await act(async () => { click('定位目录 #f1') })
  await act(async () => { click('定位目录 #f2') })
  fireEvent.click(screen.getByLabelText(/同意使用重新授权的目录/))
  fireEvent.click(screen.getByLabelText(/我已了解 APFS/))
  expect(confirm.hasAttribute('disabled')).toBe(false)
})

it('快捷键重做始终按宿主返回的最近一次撤销顺序，不按创建时间重新排序', async () => {
  await setup()
  const original = send.getMockImplementation()!
  send.mockImplementation(async (cmd, args) => {
    if (cmd !== 'hub_transfer_history') return original(cmd, args)
    return ['b', 'newest'].map((batchId,i) => ({ batchId, count: 1, action: 'move', status: 'undone', createdAt: 1000 + i, reverse: true }))
  })
  const mod = /Mac/i.test(navigator.platform) ? { metaKey: true } : { ctrlKey: true }
  fireEvent.keyDown(window, { ...mod, shiftKey:true, key:'Z' })
  expect(await screen.findByRole('button', { name:'确认重做移动 1 项' })).toBeTruthy()
  expect(calls('transfer_preview')[0]?.[1]).toMatchObject({query:{batchId:'b',action:'redo'}})
})


it('同名根后六位冲突时延长到唯一，序号不随排序变化，旧绝对路径不外露', async () => {
  fixture()
  const state = await send('hub_state_read', {}) as import('../bridge/hub').HubState
  const project = state.projects[0]!
  project.folders = ['11111111-2222-3333-4444-555551123456', '11111111-2222-3333-4444-555552123456',
    '11111111-2222-3333-4444-555552123457'].map(id => ({ ...project.folders[0]!, id, name:'归档',
      displayPath:'/Users/private/资料/归档' }))
  const labels = () => {
    const roots = transferRoots(state)
    return project.folders.map(f => roots.path({folderId:f.id,projectId:project.id,relPath:[]}))
  }
  const expected = ['#1123456 · 档案项目 · 归档', '#2123456 · 档案项目 · 归档', '#123457 · 档案项目 · 归档']
  expect(labels()).toEqual(expected)
  project.folders.reverse()
  expect(labels()).toEqual(expected.reverse())
})

it.each(['按钮', '撤销快捷键'])('最近访问修订尚未返回时，%s 不提前打开真实文件记录，返回后仍可进入回收站', async trigger => {
  const { mount } = fixture()
  const base = send.getMockImplementation()!
  let finish!: () => void
  const pending = new Promise<void>(resolve => { finish = resolve })
  send.mockImplementation(async (cmd, args) => {
    if (cmd === 'hub_transfer_history') return []
    if (cmd === 'hub_project_touch') {
      await pending
      return { ...await base(cmd, args) as object, revision: 2 }
    }
    return base(cmd, args)
  })
  const mounted = mount('manage')
  const button = await screen.findByTitle('文件操作记录') as HTMLButtonElement
  const early = button.disabled
  const launch = () => trigger === '按钮' ? fireEvent.click(button)
    : fireEvent.keyDown(window, { key: 'z', ...(/Mac/i.test(navigator.platform) ? { metaKey: true } : { ctrlKey: true }) })
  await act(async () => { launch() })
  const earlyReads = calls('transfer_history').length
  await act(async () => { finish() })
  await mounted
  expect(earlyReads).toBe(0)
  expect(early).toBe(true)
  expect(button.disabled).toBe(false)
  await act(async () => { launch() })
  click('回收站')
  expect(screen.getByText('回收站为空')).toBeTruthy()
  expect(calls('transfer_history')).toHaveLength(1)
})

it.each(['TRANSFER_PENDING','TRANSFER_TRASH_HELD'])('托管原件保护阻止删除 %s，详情保留输入并指引恢复', async code => {
  const { mount } = fixture()
  const original = send.getMockImplementation()!
  send.mockImplementation(async (cmd,args) => {
    if (cmd === 'hub_project_delete') throw { code, message:'/private/secret' }
    return original(cmd,args)
  })
  await mount('manage')
  fireEvent.click(screen.getByTitle('详情表单'))
  fireEvent.change(screen.getByPlaceholderText('输入姓名'), {target:{value:'待确认的联系人'}})
  click('移除项目')
  await act(async () => { click('确认移除') })
  const message = document.querySelector('.hub-detail-page [role=alert]')?.textContent
  expect(message).toContain('文件操作记录')
  expect(message).toMatch(code==='TRANSFER_PENDING' ? /预演继续/ : /回收站.*预演恢复/)
  expect(message).toMatch(/原项目.*重新授权.*原目录/)
  expect(screen.getByDisplayValue('待确认的联系人')).toBeTruthy()
  expect(screen.queryByText(/已移除项目|private/)).toBeNull()
  expect(calls('project_delete')).toHaveLength(1)
  expect(calls('project_link_folder')).toHaveLength(0)
})

it('项目速览删除遇托管原件仍留在速览，取消解除删除确认', async () => {
  const { mount } = fixture()
  const original = send.getMockImplementation()!
  send.mockImplementation(async (cmd,args) => {
    if (cmd === 'hub_project_delete') throw {code:'TRANSFER_TRASH_HELD'}
    return original(cmd,args)
  })
  await mount('manage')
  fireEvent.click(screen.getAllByRole('button',{name:/^项目/})[0]!)
  fireEvent.click(document.querySelector('.hub-proj-card')!)
  fireEvent.keyDown(window,{code:'Space',key:' '})
  click('移除项目')
  await act(async () => { click('确认移除') })
  expect(screen.getByRole('dialog',{name:'档案项目'}).textContent).toMatch(/回收站.*预演恢复/)
  click('取消')
  expect(screen.getByText('移除项目')).toBeTruthy()
  expect(screen.queryByText(/回收站.*预演恢复/)).toBeNull()
  expect(calls('project_delete')).toHaveLength(1)
})

it('速览删除成功才结束确认，下一张项目卡片单击不自动弹出速览', async () => {
  const { mount } = fixture()
  const original = send.getMockImplementation()!
  const state = await original('hub_state_read', {}) as import('../bridge/hub').HubState
  state.projects.push({ ...state.projects[0]!, id:'unrelated', name:'相邻项目', folders:[] })
  send.mockImplementation(async (cmd,args) => {
    if (cmd === 'hub_project_delete') return { ...state, revision:2, projects:[state.projects[0]] }
    return original(cmd,args)
  })
  await mount('manage')
  fireEvent.click(screen.getAllByRole('button',{name:/^项目/})[0]!)
  fireEvent.click(screen.getByText('相邻项目',{selector:'.hub-proj-card-title'}))
  fireEvent.keyDown(window,{code:'Space',key:' '})
  click('移除项目')
  await act(async () => { click('确认移除') })
  expect(screen.queryByRole('dialog')).toBeNull()
  fireEvent.click(screen.getByText('档案项目',{selector:'.hub-proj-card-title'}))
  expect(screen.queryByRole('dialog')).toBeNull()
  expect(calls('project_delete')).toHaveLength(1)
})
