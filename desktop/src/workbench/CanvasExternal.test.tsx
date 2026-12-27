// @vitest-environment jsdom
import { act, cleanup, fireEvent, screen, waitFor, within } from '@testing-library/react'
import { afterEach, expect, it, vi } from 'vitest'
import { fixture, send } from './canvasFixture'

vi.mock('@tauri-apps/api/core', () => ({ invoke: vi.fn() }))
afterEach(() => { cleanup(); send.mockReset() })
const calls = (name = 'external_action') => send.mock.calls.filter(([cmd]) => cmd === 'hub_' + name)
const menu = (item: HTMLElement, name: string) => {
  fireEvent.contextMenu(item)
  fireEvent.click(screen.getByRole('menuitem', { name: name === '打开' ? /^打开Enter$/ : name === '复制名称' ? /^复制名称/ : name }))
}
async function setup() {
  const { mount, controls } = fixture()
  const original = send.getMockImplementation()!
  const flags = { error: '', text: '原始正文', path: ['合同.txt'], wrong: false }
  send.mockImplementation(async (cmd, args) => {
    const { query, folderId, relPath } = args as { query: {action: string; kind: string; stableId: string;expectedRevision:number;catalogRevision:string}; folderId: string; relPath: string[] }
    if (cmd === 'hub_external_action') {
      if (flags.error) throw { code: flags.error, message: '/private/财务' }
      const changed = query.action === 'recheck'
      return { ...query, revision: query.expectedRevision, catalogRevision: changed ? 'c2' : query.catalogRevision,
        stableId: flags.wrong ? 'other' : query.stableId, relPath: query.kind === 'folder' ? [] : changed ? flags.path : ['合同.txt'] }
    }
    if (cmd === 'hub_external_copy_text') return
    if (cmd === 'hub_project_file_preview') return { folderId, relPath, fileKey: (folderId === 'f1' ? 'a' : 'b').repeat(64), kind: 'text', name: relPath[0], text: flags.text,
      warnings: [], pages: [], rows: [], archiveEntries: [], sizeBytes: 10, ext: 'txt' }
    return original(cmd, args)
  })
  const [a, b] = await mount()
  return { a: a!, b: b!, flags, controls }
}

it('同名文件的双击与四种复制各次单独取证，路径及文件本体从不交给网页剪贴板', async () => {
  const { b } = await setup()
  fireEvent.doubleClick(b)
  await waitFor(() => expect(calls()).toHaveLength(1))
  for (const [i, name] of ['复制文件','复制名称','复制相对路径','复制路径','在访达中显示','打开','选择应用打开…'].entries()) {
    menu(b, name)
    await waitFor(() => expect(calls()).toHaveLength(i + 2))
  }
  const ids = new Set<string>()
  for (const [i, action] of ['openPreferred','copyFile','copyName','copyRelativePath','copyPath','reveal','open','openWith'].entries()) {
    const args = calls()[i]![1] as { query: {operationId: string} }
    expect(args).toEqual({ version: 1, session: 'session', query: { spaceId: 's', projectId: 'p', folderId: 'f2',
      expectedRevision: 1, stableId: 'obj-f2', kind: 'file', catalogRevision: 'c1', operationId: expect.stringMatching(/^[0-9a-f-]{36}$/i), action } })
    ids.add(args.query.operationId)
  }
  expect(ids.size).toBe(8)
  expect(calls('target_resolve')).toHaveLength(8)
  expect(calls('project_item_copy_text')).toHaveLength(0)
})

it('明确启动后返回仅核验一次，按原身份刷新已经缓存的正文', async () => {
  const { a, flags } = await setup()
  fireEvent.click(a)
  await screen.findByText('原始正文')
  fireEvent.doubleClick(a)
  await waitFor(() => expect(calls()).toHaveLength(1))
  flags.text = '外部修改后的正文'
  fireEvent.blur(window)
  fireEvent.focus(window)
  await screen.findByText(flags.text)
  fireEvent.focus(window)
  expect(calls()).toHaveLength(2)
  expect(calls()[1]![1]).toMatchObject({ query: { action: 'recheck', stableId: 'obj-f1', catalogRevision: 'c1' } })
  expect(calls('project_file_preview')).toHaveLength(2)
})

it('用户取消或没有关联应用时显示脱敏反馈，不重试发送', async () => {
  const { a, flags } = await setup()
  flags.error = 'APP_UNAVAILABLE'
  fireEvent.doubleClick(a)
  await screen.findByText(/没有可用的关联应用/)
  flags.error = 'EXTERNAL_CANCELLED'
  menu(a, '选择应用打开…')
  await screen.findByText('已取消')
  fireEvent.focus(window)
  expect(document.body.textContent).not.toContain('/private/')
  expect(calls()).toHaveLength(2)
})

it('每次询问只按用户选择继续，内置偏好不打开外部应用', async () => {
  const { a, flags } = await setup()
  flags.error = 'ASK_EACH_TIME'
  fireEvent.doubleClick(a)
  const choice = await screen.findByRole('dialog', { name: '打开方式' })
  flags.error = ''
  fireEvent.click(within(choice).getByRole('button', { name: '系统默认打开' }))
  await waitFor(() => expect(calls()).toHaveLength(2))
  expect(calls()[1]![1]).toMatchObject({query:{action:'open',stableId:'obj-f1'}})
  expect(calls('target_resolve')).toHaveLength(1)
  flags.error = 'BUILTIN_PREVIEW'
  fireEvent.doubleClick(a)
  await screen.findByText('原始正文')
  expect(calls()).toHaveLength(3)
})

it('跨根多选按原序核验，一次复制，不读取完整路径回网页', async () => {
  const { a, b } = await setup()
  fireEvent.click(b, { metaKey:true })
  fireEvent.click(a, { metaKey:true })
  fireEvent.keyDown(window, { key:'c', ctrlKey:true })
  await waitFor(() => expect(calls('external_copy_text')).toHaveLength(1))
  expect(calls('external_copy_text')[0]![1]).toEqual({version:1,session:'session',query:{ spaceId:'s',expectedRevision:1,
    operationId: expect.any(String),action:'copyName', items:['f2','f1'].map(folderId=>({folderId,projectId:'p',stableId:'obj-'+folderId,kind:'file',catalogRevision:'c1'})) }})
  expect(calls('project_item_copy_text')).toHaveLength(0)
})

it('目录撤权后丢弃迟到的身份结果，不向系统转发', async () => {
  const { a } = await setup()
  const original = send.getMockImplementation()!
  let release!: () => void
  const blocked = new Promise<void>(resolve => { release = resolve })
  send.mockImplementation(async (cmd, args) => {
    if (cmd === 'hub_target_resolve') await blocked
    return original(cmd, args)
  })
  fireEvent.doubleClick(a)
  expect(calls('target_resolve')).toHaveLength(1)
  await act(async () => { window.dispatchEvent(new Event('folderweave-hub-roots-changed')); release() })
  expect(calls()).toHaveLength(0)
})

it('只有左键按住独立手柄并越过阈值才拖出，移动事件不会重发', async () => {
  const { a } = await setup()
  fireEvent.click(a)
  const handle = await screen.findByText('拖出副本')
  const point = (name: string, x: number) => fireEvent(handle, new MouseEvent(name, {
    bubbles: true, cancelable: true, buttons: 1, clientX: x, clientY: 10,
  }))
  point('pointerdown', 10)
  point('pointermove', 12)
  expect(calls()).toHaveLength(0)
  point('pointermove', 20)
  point('pointermove', 30)
  await waitFor(() => expect(calls()).toHaveLength(1))
  expect(calls()[0]![1]).toMatchObject({query:{action:'dragOut',stableId:'obj-f1'}})
  expect(calls('transfer_preview')).toHaveLength(0)
  point('pointerup', 30)
  await act(async () => {
    point('pointerdown', 10)
    point('pointermove', 30)
    point('pointerup', 30)
  })
  expect(calls()).toHaveLength(1)
})

it('目录使用空相对路径核验，无实体复制菜单；回执不符禁止展示成功', async () => {
  const { flags } = await setup()
  const root = document.querySelectorAll<HTMLElement>('.hub-pcanvas-folder-root')[1]!
  fireEvent.contextMenu(root)
  expect(screen.queryByRole('menuitem', { name: '复制文件' })).toBeNull()
  flags.wrong = true
  fireEvent.click(screen.getByRole('menuitem', {name: '复制路径'}))
  await screen.findByText(/原件身份已变化/)
  expect(calls('target_resolve')[0]![1]).toMatchObject({query:{kind:'folder',folderId:'f2',selector:{by:'entry',relPath:[]}}})
  expect(calls()[0]![1]).toMatchObject({query:{kind:'folder',stableId:'dir-f2',action:'copyPath'}})
  expect(screen.queryByText('已复制到剪贴板')).toBeNull()
})

it('返回时原件失联先卸预览，不能让同名替代文件承接旧预览', async () => {
  const { a, flags } = await setup()
  fireEvent.click(a)
  await screen.findByText('原始正文')
  fireEvent.doubleClick(a)
  await waitFor(() => expect(calls()).toHaveLength(1))
  flags.error = 'NOT_FOUND'
  fireEvent.focus(window)
  await screen.findByText(/原件已失联/)
  expect(screen.queryByText('原始正文')).toBeNull()
  expect(calls('project_file_preview')).toHaveLength(1)
  expect(screen.getAllByTitle('合同.txt')).toHaveLength(1)
})

it.each(['画布', '缩略图', '详细列表'])('%s 首击弹出预览遮挡原文件，第二击与 dblclick 在预览正文上时只打开原件', async mode => {
  const { a } = await setup()
  if (mode !== '画布') fireEvent.click(screen.getByTitle(mode))
  const file = mode === '画布' ? a : (await screen.findAllByTitle('合同.txt'))[0]!
  const point = { clientX: 321, clientY: 201 }
  fireEvent.click(file, { ...point, detail: 1 })
  const body = await screen.findByText('原始正文')
  expect(calls()).toHaveLength(0)
  fireEvent.click(body, { ...point, detail: 2 })
  fireEvent.doubleClick(body, { ...point, detail: 2 })
  await waitFor(() => expect(calls()).toHaveLength(1))
  expect(calls()[0]![1]).toMatchObject({ query:{action:'openPreferred',stableId:'obj-f1'} })
  fireEvent.click(body, { ...point, detail: 1 })
  fireEvent.click(body, { ...point, detail: 2 })
  fireEvent.doubleClick(body, { ...point, detail: 2 })
  expect(calls('target_resolve')).toHaveLength(1)
})

it.each(['焦点移出','坐标变化','键盘干预'])('%s 后第二次点击预览不能借前一次点击打开原件', async cause => {
  const { a } = await setup()
  fireEvent.click(a, { clientX:321, clientY:201, detail:1 })
  const body = await screen.findByText('原始正文')
  if (cause === '焦点移出') fireEvent.blur(window)
  if (cause === '键盘干预') fireEvent.keyDown(window, {key:'Tab'})
  const point = { clientX:cause === '坐标变化' ? 355 : 321, clientY:201, detail:2 }
  fireEvent.click(body, point)
  fireEvent.doubleClick(body, point)
  expect(calls('target_resolve')).toHaveLength(1)
  expect(calls('target_resolve')[0]![1]).toMatchObject({query:{selector:{by:'entry',relPath:['合同.txt']}}})
  expect(calls()).toHaveLength(0)
})

it('引用卡用已核实的稳定记录，不按同名文件重找，双击和右键均有键盘替代', async () => {
  const { mount, meta, controls } = fixture()
  meta().freeCards.push({ id:'r', title:'', content:'', color:'#fff', x:30, y:20, createdAt:1, kind:'reference',
    reference:{spaceId:'s',projectId:'p',folderId:'f2',kind:'file',stableId:'obj-f2'} })
  controls.resolveError = 'AMBIGUOUS'
  const original = send.getMockImplementation()!
  send.mockImplementation(async (cmd,args) => {
    if (cmd === 'hub_external_action') {
      const {query} = args as {query:{action:string}}
      return {...query,revision:1,relPath:['合同.txt']}
    }
    return original(cmd,args)
  })
  await mount()
  const name = await screen.findByTitle('f2 / 合同.txt')
  const point = {clientX:40, clientY:25}
  fireEvent.click(name, {...point,detail:1})
  fireEvent.click(name, {...point,detail:2})
  fireEvent.doubleClick(name, {...point,detail:2})
  await waitFor(() => expect(calls()).toHaveLength(1))
  menu(name, '复制文件')
  await waitFor(() => expect(calls()).toHaveLength(2))
  fireEvent.keyDown(name,{key:'Enter'})
  await waitFor(() => expect(calls()).toHaveLength(3))
  for (const [i, action] of ['openPreferred','copyFile','openPreferred'].entries()) {
    expect(calls()[i]![1]).toMatchObject({query:{action,stableId:'obj-f2',catalogRevision:'c1'}})
  }
  expect(calls('target_resolve')).toHaveLength(0)
})

it('切回窗口早于打开回执时仍核验一次，改名后预览只读核实返回的新路径', async () => {
  const { a, flags } = await setup()
  let release!: () => void
  const block = new Promise<void>(r => { release = r })
  const original = send.getMockImplementation()!
  send.mockImplementation(async (cmd,args) => {
    if (cmd === 'hub_external_action' && calls().length === 1) await block
    return original(cmd,args)
  })
  fireEvent.click(a)
  await screen.findByText('原始正文')
  fireEvent.doubleClick(a)
  await waitFor(() => expect(calls()).toHaveLength(1))
  flags.path = ['新合同.txt']
  flags.text = '外部另存'
  fireEvent.blur(window)
  fireEvent.focus(window)
  await act(async () => { release() })
  await screen.findByText('外部另存')
  expect(calls('project_file_preview').at(-1)?.[1]).toMatchObject({folderId:'f1',relPath:flags.path})
  expect(calls()).toHaveLength(2)
})

it('文件上按 Enter 触发一次偏好打开，不接受输入法、组合键或自动重复按键', async () => {
  const { b } = await setup()
  for (const modifier of [{repeat:true},{isComposing:true},{metaKey:true}]) fireEvent.keyDown(b,{key:'Enter',...modifier})
  expect(calls('target_resolve')).toHaveLength(0)
  fireEvent.keyDown(b,{key:'Enter'})
  await waitFor(() => expect(calls()).toHaveLength(1))
  expect(calls()[0]![1]).toMatchObject({query:{stableId:'obj-f2',action:'openPreferred'}})
})

it.each(['缩略图', '详细列表'])('%s 预览挤动列表时第二击落在相邻文件夹也只打开首击原件', async mode => {
  const { mount } = fixture()
  const original = send.getMockImplementation()!
  send.mockImplementation(async (cmd, args) => {
    if (cmd === 'hub_external_action') {
      const {query} = args as {query:{action:string}}
      return {...query,revision:1,relPath:['合同.txt']}
    }
    if (cmd === 'hub_project_file_preview') return {folderId:'f1',relPath:['合同.txt'],name:'合同.txt',kind:'text',
      text:'原始正文',pages:[],rows:[],warnings:[],archiveEntries:[],sizeBytes:10,ext:'txt'}
    const result = await original(cmd, args)
    if (cmd === 'hub_project_folder_entries') {
      const listing = result as {entries:unknown[];totalCount:number}
      listing.entries.unshift({kind:'folder',name:'合同归档',relPath:['合同归档'],ext:'',sizeBytes:null,modifiedAt:null,childCount:0})
      listing.totalCount++
    }
    return result
  })
  await mount()
  fireEvent.click(screen.getByTitle(mode))
  const name = await screen.findByTitle('合同.txt')
  const folder = screen.getByTitle('合同归档')
  const point = { clientX:154,clientY:330 }
  fireEvent.click(name,{...point,detail:1})
  fireEvent.click(folder,{...point,detail:2})
  fireEvent.doubleClick(folder,{...point,detail:2})
  await waitFor(() => expect(calls()).toHaveLength(1))
  expect(calls()[0]![1]).toMatchObject({query:{action:'openPreferred',stableId:'obj-f1'}})
  expect(calls('project_folder_summary')).toHaveLength(0)
  expect(calls('project_folder_entries').every(([,args]) => !(args as {relPath:string[]}).relPath.length)).toBe(true)
})

it('重查后到读取之间同名换件时仍须按最新取证读取，拒绝后不回退路径，另一根预览仍可用', async () => {
  const { a, b, flags } = await setup()
  fireEvent.click(b)
  await screen.findByText('原始正文')
  flags.text = '甲方原件'
  fireEvent.click(a)
  await screen.findByText(flags.text)
  fireEvent.doubleClick(a)
  await waitFor(() => expect(calls()).toHaveLength(1))
  const original = send.getMockImplementation()!
  flags.text = '不应出现的替代内容'
  send.mockImplementation(async (cmd,args) => {
    if (cmd === 'hub_project_file_preview' && (args as {proof?:unknown}).proof) throw {code:'IDENTITY_CHANGED'}
    return original(cmd,args)
  })
  await act(async () => { fireEvent.focus(window) })
  expect(calls('project_file_preview').at(-1)?.[1]).toMatchObject({projectId:'p',folderId:'f1',relPath:['合同.txt'],
    proof:{spaceId:'s',stableId:'obj-f1',expectedRevision:1,catalogRevision:'c2'}})
  expect(screen.queryByText(flags.text)).toBeNull()
  expect(screen.queryByText('甲方原件')).toBeNull()
  fireEvent.click(b)
  await screen.findByText('原始正文')
  expect(calls('project_file_preview')).toHaveLength(3)
})

it('系统阻止脚本格式打开，不撤销整个根的授权', async () => {
  const { a, flags } = await setup()
  flags.error = 'EXTERNAL_FORMAT_BLOCKED'
  fireEvent.doubleClick(a)
  await screen.findByText(/此格式不允许外部打开/)
  expect(screen.getAllByTitle('合同.txt')).toHaveLength(2)
  expect(calls()).toHaveLength(1)
})

it.each([true,false])('选择应用时返回焦点早于回执，仅成功后重查（本次成功 %s）', async success => {
  const { a, flags } = await setup()
  const original = send.getMockImplementation()!
  let release!: () => void
  const held = new Promise<void>(r=>{release = r})
  send.mockImplementation(async (cmd,args) => {
    if (cmd === 'hub_external_action' && calls().length === 1) await held
    return original(cmd,args)
  })
  if (!success) flags.error = 'EXTERNAL_CANCELLED'
  menu(a,'选择应用打开…')
  await waitFor(() => expect(calls()).toHaveLength(1))
  fireEvent.blur(window)
  fireEvent.focus(window)
  await act(async () => { release() })
  expect(calls().map(([,args]) => (args as {query:{action:string}}).query.action))
    .toEqual(success ? ['openWith','recheck'] : ['openWith'])
  if (!success) await screen.findByText('已取消')
  fireEvent.focus(window)
  expect(calls()).toHaveLength(success ? 2 : 1)
})

const changed = (extra: Record<string, string> = {}) => window.dispatchEvent(new CustomEvent('folderweave-hub-file-changed', {
  detail: {spaceId:'s',projectId:'p',folderId:'f1',stableId:'obj-f1',fileKey:'a'.repeat(64),...extra},
}))

it('收到另一窗口通知仅刷新同根同物理件，不回送 recheck 或清除其他根同名预览', async () => {
  const { a, b, flags } = await setup()
  fireEvent.click(b)
  await screen.findByText('原始正文')
  flags.text = '旧正文'
  fireEvent.click(a)
  await screen.findByText(flags.text)
  flags.text = '另一个窗口修改'
  await act(async () => {
    changed({spaceId:'other'})
    changed({projectId:'q'})
    changed({fileKey:'c'.repeat(64),stableId:'unrelated'})
    changed({folderId:'f2'})
  })
  expect(calls('target_resolve')).toHaveLength(2)
  expect(screen.getByText('旧正文')).toBeTruthy()
  await act(async () => { changed() })
  await screen.findByText(flags.text)
  expect(calls('target_resolve')).toHaveLength(3)
  expect(calls('target_resolve')[2]![1]).toMatchObject({query:{selector:{by:'record',stableId:'obj-f1'}}})
  expect(calls('project_file_preview').at(-1)?.[1]).toMatchObject({folderId:'f1',proof:{stableId:'obj-f1',catalogRevision:'c1'}})
  expect(calls()).toHaveLength(0)
  fireEvent.click(b)
  await screen.findByText('原始正文')
  expect(calls('project_file_preview')).toHaveLength(3)
})

it('首次预览回包迟于其他窗口文件通知，不能回填旧流', async () => {
  const { a, flags } = await setup()
  let release!: () => void
  const block = new Promise<void>(r=>{release=r})
  const original = send.getMockImplementation()!
  send.mockImplementation(async (cmd,args) => {
    const reply = await original(cmd,args)
    if (cmd === 'hub_project_file_preview' && calls('project_file_preview').length === 1) await block
    return reply
  })
  fireEvent.click(a)
  await act(async () => {
    changed()
    flags.text = '重新取得的正文'
    release()
  })
  await screen.findByText('重新取得的正文')
  expect(screen.queryByText('原始正文')).toBeNull()
  expect(calls()).toHaveLength(0)
})

it('媒体重查未完成时重复单击不回退普通读取，原流立即卸载且不影响同名另一根', async () => {
  const { a, b } = await setup()
  let release!: () => void
  const held = new Promise<void>(r=>{release=r})
  const original = send.getMockImplementation()!
  send.mockImplementation(async (cmd,args) => {
    const {folderId,proof,query} = args as {folderId:string;proof?:{catalogRevision:string};query?:{action:string}}
    if (cmd === 'hub_external_action' && query?.action === 'recheck') await held
    const result = await original(cmd,args)
    if (cmd !== 'hub_project_file_preview') return result
    return { ...result as object, kind:'image', streamUrl:'preview://local/' + folderId + (proof?.catalogRevision === 'c2' ? '-new' : '-old') }
  })
  const src = () => document.querySelector('.hub-preview-image-stage img')?.getAttribute('src')
  fireEvent.click(b)
  await waitFor(() => expect(src()).toBe('preview://local/f2-old'))
  fireEvent.click(a)
  await waitFor(() => expect(src()).toBe('preview://local/f1-old'))
  fireEvent.doubleClick(a)
  await waitFor(() => expect(calls()).toHaveLength(1))
  fireEvent.focus(window)
  expect(src()).toBeUndefined()
  await act(async () => { fireEvent.click(a) })
  expect(src()).toBeUndefined()
  expect(calls('project_file_preview')).toHaveLength(2)
  await act(async () => { release() })
  expect(src()).toBe('preview://local/f1-new')
  fireEvent.click(b)
  expect(src()).toBe('preview://local/f2-old')
  expect(calls('project_file_preview')).toHaveLength(3)
})

it('选择应用面板关闭先回焦，编辑器再接管，窗口仍可见时等待真正返回才刷新', async () => {
  const { a, flags } = await setup()
  const original = send.getMockImplementation()!
  let release!: () => void
  const held = new Promise<void>(r => { release = r })
  send.mockImplementation(async (cmd,args) => {
    if (cmd === 'hub_external_action' && calls().length === 1) await held
    return original(cmd,args)
  })
  fireEvent.click(a)
  await screen.findByText('原始正文')
  menu(a,'选择应用打开…')
  await waitFor(() => expect(calls()).toHaveLength(1))
  fireEvent.blur(window)
  fireEvent.focus(window)
  fireEvent.blur(window)
  expect(document.hidden).toBe(false)
  await act(async () => { release() })
  await act(async () => { fireEvent(document,new Event('visibilitychange')) })
  expect(calls()).toHaveLength(1)
  flags.text = '保存完毕的文档'
  fireEvent.focus(window)
  await screen.findByText(flags.text)
  expect(calls()).toHaveLength(2)
  expect(calls()[1]![1]).toMatchObject({query:{action:'recheck',stableId:'obj-f1'}})
})

it.each(['原件','同名换件','再次展开'])('外部返回后改其他节点备注，抽屉按新修订核实原稳定身份（%s）', async kind => {
  const { a, b, flags } = await setup()
  fireEvent.click(a)
  await screen.findByText('原始正文')
  fireEvent.doubleClick(a)
  await waitFor(() => expect(calls()).toHaveLength(1))
  flags.text = '外部编辑后的文档'
  fireEvent.focus(window)
  await screen.findByText(flags.text)
  fireEvent.keyDown(b,{key:'e'})
  const save = await screen.findByRole('button',{name:'确定'})
  await waitFor(() => expect((save as HTMLButtonElement).disabled).toBe(false))
  fireEvent.change(screen.getByPlaceholderText(/输入关于/),{target:{value:'独立备注'}})
  await act(async () => { fireEvent.click(save) })
  await screen.findByRole('button',{name:'编辑备注 · 合同.txt'})
  const original = send.getMockImplementation()!
  const before = calls('target_resolve').length
  send.mockImplementation(async (cmd,args) => {
    const result = await original(cmd,args)
    if (cmd === 'hub_target_resolve' && kind === '同名换件') return {...result as object,stableId:'replacement'}
    return result
  })
  if (kind === '再次展开') {
    fireEvent.click(screen.getByRole('button',{name:'关闭预览'}))
    fireEvent.click(screen.getByTitle(/打开或关闭右侧文件/))
  } else {
    fireEvent.click(screen.getByRole('button',{name:'复制文件'}))
  }
  await waitFor(() => expect(calls('target_resolve')[before]?.[1]).toMatchObject({
    query:{folderId:'f1',expectedRevision:2,selector:{by:'record',stableId:'obj-f1'}},
  }))
  if (kind === '同名换件') {
    await screen.findByText(/原件身份已变化/)
    expect(calls()).toHaveLength(2)
  } else if (kind === '再次展开') {
    await screen.findByText(flags.text)
    expect(calls('project_file_preview').at(-1)?.[1]).toMatchObject({proof:{stableId:'obj-f1',expectedRevision:2}})
  } else {
    await screen.findByText('已复制文件，可粘贴副本')
    expect(calls().at(-1)?.[1]).toMatchObject({query:{action:'copyFile',expectedRevision:2,stableId:'obj-f1'}})
    expect(screen.getByText(flags.text)).toBeTruthy()
    expect(screen.getAllByTitle(/^合同.txt/).length).toBeGreaterThanOrEqual(2)
  }
})

it.each(['首次预览', '关闭后缓存命中'])('%s外发必须沿用正文原件证明，不可改为同名替换件', async phase => {
  const { a, flags } = await setup()
  fireEvent.click(a)
  await screen.findByText('原始正文')
  const original = send.getMockImplementation()!
  send.mockImplementation(async (cmd,args) => {
    const result = await original(cmd,args)
    if (cmd === 'hub_target_resolve') return {...result as object, stableId:'replacement', catalogRevision:'other'}
    return result
  })
  if (phase === '关闭后缓存命中') {
    fireEvent.click(screen.getByRole('button',{name:'关闭预览'}))
    fireEvent.click(a)
    await screen.findByText('原始正文')
  }
  flags.error = 'RESCAN_REQUIRED'
  fireEvent.click(screen.getByRole('button',{name:'复制文件'}))
  await screen.findByText(/目录已变化/)
  expect(calls()).toHaveLength(1)
  expect(calls()[0]![1]).toMatchObject({query:{action:'copyFile',stableId:'obj-f1',catalogRevision:'c1'}})
  expect(calls('project_file_preview')).toHaveLength(1)
  expect(calls('project_file_preview')[0]![1]).toMatchObject({proof:{
    expectedRevision:1, stableId:'obj-f1', catalogRevision:'c1', spaceId:'s',
  }})
})

it('首次身份有歧义只能预览，不能按路径外发', async () => {
  const { a, controls } = await setup()
  controls.resolveError = 'AMBIGUOUS'
  fireEvent.click(a)
  await screen.findByText('原始正文')
  expect(screen.queryByText('复制文件')).toBeNull()
  expect(screen.queryByText('拖出副本')).toBeNull()
  expect(screen.queryByTitle('用本机默认应用打开')).toBeNull()
  expect(screen.queryByTitle('在访达中显示')).toBeNull()
  expect(calls()).toHaveLength(0)
})

it.each(['修订变化','撤权'])('外部编辑期间%s，返回只重查仍授权的原件一次', async mode => {
  const {a,b,flags} = await setup()
  fireEvent.click(a)
  await screen.findByText('原始正文')
  fireEvent.doubleClick(a)
  await waitFor(() => expect(calls()).toHaveLength(1))
  fireEvent.blur(window)
  fireEvent.keyDown(b,{key:'e'})
  const save = await screen.findByRole('button',{name:'确定'})
  await waitFor(() => expect((save as HTMLButtonElement).disabled).toBe(false))
  fireEvent.change(screen.getByPlaceholderText(/输入关于/),{target:{value:'独立备注'}})
  await act(async () => { fireEvent.click(save) })
  await screen.findByRole('button',{name:'编辑备注 · 合同.txt'})
  flags.text = '外部重新保存'
  if (mode === '撤权') await act(async () => { window.dispatchEvent(new Event('folderweave-hub-roots-changed')) })
  await act(async () => { fireEvent.focus(window); fireEvent.focus(window) })
  expect(calls()).toHaveLength(mode === '撤权' ? 1 : 2)
  if (mode === '撤权') {
    expect(screen.queryByText(flags.text)).toBeNull()
    return
  }
  expect(calls()[1]![1]).toMatchObject({query:{action:'recheck',stableId:'obj-f1',expectedRevision:2}})
  expect(calls('project_file_preview').at(-1)?.[1]).toMatchObject({proof:{stableId:'obj-f1',expectedRevision:2,catalogRevision:'c2'}})
  expect(screen.getByText(flags.text)).toBeTruthy()
})

it('跨目录批量复制最终核验首根失联，不能误撤末根权限或重发复制', async () => {
  const {a,b} = await setup()
  const original = send.getMockImplementation()!
  send.mockImplementation(async (cmd,args) => {
    if (cmd === 'hub_external_copy_text') throw {code:'ACCESS_DENIED'}
    if (cmd === 'hub_target_resolve' && calls('external_copy_text').length) {
      const {query} = args as {query: {folderId:string}}
      if (query.folderId === 'f1') throw {code:'VOLUME_OFFLINE'}
    }
    return original(cmd,args)
  })
  fireEvent.click(a,{metaKey:true})
  fireEvent.click(b,{metaKey:true})
  await act(async () => { fireEvent.keyDown(window,{key:'c',ctrlKey:true}) })
  expect(calls('external_copy_text')).toHaveLength(1)
  expect(document.querySelector('[data-canvas-node-key="node:f1::合同.txt"]')).toBeNull()
  expect(document.querySelector('[data-canvas-node-key="node:f2::合同.txt"]')).toBeTruthy()
  expect(calls('target_resolve').slice(2).map(([,args]) => (args as {query:{selector:unknown}}).query.selector))
    .toEqual([{by:'record',stableId:'obj-f1'},{by:'record',stableId:'obj-f2'}])
  expect(calls()).toHaveLength(0)
})

it('缩略图仅按页读取，抽屉单独核实并保留它自己的正文与凭据', async () => {
  const { mount } = fixture()
  const original = send.getMockImplementation()!
  const name = '合同.png'
  send.mockImplementation(async (cmd,args) => {
    const {folderId,relPath,proof} = args as {folderId:string; relPath:string[]; proof?:unknown}
    if (cmd === 'hub_project_folder_entries' && folderId === 'f1') return {folderId,relPath,entries:[
      {name,relPath:[name],kind:'file',ext:'png',sizeBytes:101,childCount:null,modifiedAt:null},
    ],totalCount:1,truncated:false}
    if (cmd === 'hub_project_file_preview') return {folderId,relPath,name,kind:'image',ext:'png',
      streamUrl:proof ? 'preview://bound' : 'preview://thumb',sizeBytes:101,warnings:[],pages:[],rows:[],archiveEntries:[]}
    const result = await original(cmd,args)
    return cmd === 'hub_target_resolve' ? {...result as object,relPath:[name]} : result
  })
  await mount()
  fireEvent.click(screen.getByTitle('缩略图'))
  await waitFor(() => expect(document.querySelector('.hub-thumb-img-preview')?.getAttribute('src')).toBe('preview://thumb'))
  expect(calls('target_resolve')).toHaveLength(0)
  fireEvent.click(screen.getByTitle(name))
  await waitFor(() => expect(document.querySelector('.hub-preview-image-stage img')?.getAttribute('src')).toBe('preview://bound'))
  expect(calls('target_resolve')).toHaveLength(1)
  const previews = calls('project_file_preview')
  expect(previews[0]?.[1]).not.toHaveProperty('proof')
  expect(previews.find(([,args]) => !!(args as {proof?:unknown}).proof)?.[1]).toMatchObject({
    proof:{stableId:'obj-f1',expectedRevision:1,catalogRevision:'c1'},
  })
})

it('首次预览取证未回时撤权，迟到结果不能用来读取正文或外发', async () => {
  const {a} = await setup()
  let release!: () => void
  const pending = new Promise<void>(resolve => {release = resolve})
  const original = send.getMockImplementation()!
  send.mockImplementation(async (cmd,args) => {
    if (cmd === 'hub_target_resolve') await pending
    return original(cmd,args)
  })
  fireEvent.click(a)
  expect(calls('target_resolve')).toHaveLength(1)
  expect(screen.queryByText('复制文件')).toBeNull()
  await act(async () => { window.dispatchEvent(new Event('folderweave-hub-roots-changed')); release() })
  expect(calls('project_file_preview')).toHaveLength(0)
  expect(calls()).toHaveLength(0)
})

it('首击取证在途时第二击落到抽屉，共用首次核验，不允许重找同名文件', async () => {
  const {a} = await setup()
  let release!: () => void
  const pending = new Promise<void>(resolve => {release = resolve})
  const original = send.getMockImplementation()!
  send.mockImplementation(async (cmd,args) => {
    if (cmd === 'hub_target_resolve' && calls('target_resolve').length === 1) await pending
    const result = await original(cmd,args)
    if (cmd === 'hub_target_resolve' && calls('target_resolve').length > 1) return {...result as object,stableId:'replacement'}
    return result
  })
  const point = {clientX:42,clientY:110}
  fireEvent.click(a,{...point,detail:1})
  const drawer = document.querySelector('.hub-preview-drawer')!
  fireEvent.click(drawer,{...point,detail:2})
  fireEvent.doubleClick(drawer,{...point,detail:2})
  await act(async () => { release() })
  expect(calls('target_resolve')).toHaveLength(1)
  expect(calls()).toHaveLength(1)
  expect(calls()[0]![1]).toMatchObject({query:{stableId:'obj-f1',action:'openPreferred'}})
})

it.each(['Enter','行内打开','右键复制','右键定位','快捷键','多选'])('已预览后同路径换件，%s 必须沿用原件凭据', async action => {
  const {a,b} = await setup()
  if (action === '行内打开') fireEvent.click(screen.getByTitle('详细列表'))
  const target = action === '行内打开' ? await screen.findByTitle('合同.txt') : a
  fireEvent.click(target)
  await screen.findByText('原始正文')
  const original = send.getMockImplementation()!
  send.mockImplementation(async (cmd,args) => {
    const reply = await original(cmd,args)
    if (cmd === 'hub_target_resolve' && (args as {query:{folderId:string}}).query.folderId === 'f1') {
      return {...reply as object,stableId:'replacement',catalogRevision:'changed'}
    }
    return reply
  })
  if (action === '右键复制') menu(a,'复制文件')
  if (action === '右键定位') menu(a,'在访达中显示')
  await act(async () => {
    switch (action) {
      case 'Enter': fireEvent.keyDown(a,{key:'Enter'}); break
      case '行内打开': fireEvent.click(within(target.closest('tr')!).getByRole('button',{name:'打开'})); break
      case '快捷键': fireEvent.keyDown(a,{key:'c',ctrlKey:true}); break
    }
  })
  if (action === '多选') {
    fireEvent.click(b,{metaKey:true})
    fireEvent.click(a,{metaKey:true})
    await act(async () => { fireEvent.keyDown(window,{key:'c',ctrlKey:true}) })
    expect(calls('external_copy_text')).toHaveLength(1)
    expect(calls('external_copy_text')[0]![1]).toMatchObject({query:{items:[
      {folderId:'f2',stableId:'obj-f2'},{folderId:'f1',stableId:'obj-f1',catalogRevision:'c1'},
    ]}})
  } else {
    expect(calls()).toHaveLength(1)
    expect(calls()[0]![1]).toMatchObject({query:{folderId:'f1',stableId:'obj-f1',catalogRevision:'c1'}})
  }
})

it('身份未核实的正文禁止从节点、右键和多选另按路径外发', async () => {
  const {a,b,controls} = await setup()
  controls.resolveError = 'AMBIGUOUS'
  fireEvent.click(a)
  await screen.findByText('原始正文')
  controls.resolveError = ''
  await act(async () => { fireEvent.keyDown(a,{key:'Enter'}) })
  menu(a,'复制文件')
  fireEvent.click(b,{metaKey:true})
  fireEvent.click(a,{metaKey:true})
  await act(async () => { fireEvent.keyDown(window,{key:'c',ctrlKey:true}) })
  expect(calls()).toHaveLength(0)
  expect(calls('external_copy_text')).toHaveLength(0)
  expect(calls('target_resolve').filter(([,args]) => (args as {query:{folderId:string}}).query.folderId === 'f1')).toHaveLength(1)
  expect(screen.getByText('原始正文')).toBeTruthy()
})

it.each(['通过', '同名换件', '撤权'])('换回旧修订的预览同步移除上一件正文，双击共用在途的原记录续证（%s）', async result => {
  const {a,b,flags} = await setup()
  fireEvent.click(a)
  await screen.findByText('原始正文')
  flags.text = '另一根正文'
  fireEvent.click(b)
  await screen.findByText(flags.text)
  fireEvent.keyDown(b,{key:'e'})
  const save = await screen.findByRole('button',{name:'确定'})
  await waitFor(() => expect((save as HTMLButtonElement).disabled).toBe(false))
  fireEvent.change(screen.getByPlaceholderText(/输入关于/),{target:{value:'第二份备注'}})
  await act(async () => { fireEvent.click(save) })
  await screen.findByRole('button',{name:'编辑备注 · 合同.txt'})
  const original = send.getMockImplementation()!
  const before = calls('target_resolve').length
  let release!: () => void
  const pending = new Promise<void>(resolve => { release = resolve })
  send.mockImplementation(async (cmd,args) => {
    if (cmd === 'hub_target_resolve') {
      await pending
      if (result === '同名换件') return {...await original(cmd,args) as object,stableId:'replacement'}
    }
    return original(cmd,args)
  })
  flags.text = '原件续证正文'
  const point = {clientX:42,clientY:110}
  fireEvent.click(a,{...point,detail:1})
  expect(screen.queryByText('另一根正文')).toBeNull()
  expect(screen.getByText(/正在读取本地内容/)).toBeTruthy()
  fireEvent.click(a,{...point,detail:2})
  fireEvent.doubleClick(a,{...point,detail:2})
  expect(calls()).toHaveLength(0)
  if (result === '撤权') await act(async () => { window.dispatchEvent(new Event('folderweave-hub-roots-changed')) })
  await act(async () => { release() })
  expect(calls('target_resolve')).toHaveLength(before+1)
  expect(calls('target_resolve').at(-1)?.[1]).toMatchObject({query:{
    expectedRevision:2,selector:{by:'record',stableId:'obj-f1'},
  }})
  if (result !== '通过') {
    expect(calls()).toHaveLength(0)
    expect(calls('project_file_preview')).toHaveLength(2)
    expect(screen.queryByText('原始正文')).toBeNull()
    expect(screen.queryByText(flags.text)).toBeNull()
    return
  }
  expect(calls()).toHaveLength(1)
  expect(calls()[0]![1]).toMatchObject({query:{stableId:'obj-f1',expectedRevision:2,action:'openPreferred'}})
  expect(screen.getByText(flags.text)).toBeTruthy()
})

async function selectWithoutPreview(mode: '关闭' | '收起', pending: boolean) {
  const {mount} = fixture()
  const original = send.getMockImplementation()!
  let release!: () => void
  const hold = new Promise<void>(r => { release = r })
  send.mockImplementation(async (cmd,args) => {
    const {folderId,relPath,query} = args as {folderId:string;relPath:string[];query:{
      folderId:string;stableId:string;selector:{relPath:string[]}
    }}
    if (cmd === 'hub_project_folder_entries') {
      const names = folderId === 'f1' ? ['A.txt','B.txt'] : ['A.txt','合同.txt']
      return {folderId,relPath,entries:names.map(name => ({ name,relPath:[name],kind:'file',ext:'txt',
        sizeBytes:10,childCount:null,modifiedAt:null })),totalCount:names.length,truncated:false}
    }
    if (cmd === 'hub_target_resolve') {
      const path = query.selector.relPath
      return {...await original(cmd,args) as object,relPath:path,stableId:query.folderId + '-' + path[0]}
    }
    if (cmd === 'hub_project_file_preview') {
      if (pending && folderId === 'f1' && relPath[0] === 'A.txt') await hold
      return {folderId,relPath,kind:'text',name:relPath[0],text:folderId+' 正文 '+relPath[0],
        warnings:[],pages:[],rows:[],archiveEntries:[],sizeBytes:10,ext:'txt'}
    }
    if (cmd === 'hub_external_action') return {...query,revision:1,relPath:[query.stableId.slice(3)]}
    return original(cmd,args)
  })
  await mount()
  const a = screen.getAllByTitle('A.txt')[0]!
  fireEvent.click(a)
  if (pending) await waitFor(() => expect(calls('project_file_preview')).toHaveLength(1))
  else await screen.findByText('f1 正文 A.txt')
  fireEvent.click(mode === '关闭' ? screen.getByRole('button',{name:'关闭预览'}) : screen.getByTitle(/缩小到右下角/))
  fireEvent.keyDown(a,{key:'ArrowDown'})
  const b = screen.getByTitle('B.txt')
  expect(document.activeElement).toBe(b)
  return {a,b,release}
}

it.each(['关闭','收起'] as const)('%s 已展示 A 后向下选 B，回车只发送 B 的身份，未读取 B 正文', async mode => {
  const {b} = await selectWithoutPreview(mode,false)
  await act(async () => { fireEvent.keyDown(b,{key:'Enter'}) })
  expect(calls()).toHaveLength(1)
  expect(calls()[0]![1]).toMatchObject({query:{folderId:'f1',action:'openPreferred',stableId:'f1-B.txt'}})
  expect(calls('project_file_preview')).toHaveLength(1)
  expect(screen.getByTitle('B.txt')).toBe(b)
  if (mode === '收起') {
    const pill = screen.getByRole('region',{name:'已收起预览'})
    expect(within(pill).getByText('B.txt')).toBeTruthy()
    fireEvent.click(within(pill).getByText('展开预览'))
    await screen.findByText('f1 正文 B.txt')
    expect(screen.queryByText('f1 正文 A.txt')).toBeNull()
  }
})

it.each(['关闭','收起'] as const)('%s A 时正文仍在途，切到 B 后不阻塞 Enter 或让迟到的 A 接手', async mode => {
  const {b,release} = await selectWithoutPreview(mode,true)
  await act(async () => { fireEvent.keyDown(b,{key:'Enter'}); release() })
  expect(calls()).toHaveLength(1)
  expect(calls()[0]![1]).toMatchObject({query:{stableId:'f1-B.txt'}})
  fireEvent.keyDown(b,{key:' '})
  await screen.findByText('f1 正文 B.txt')
  expect(screen.queryByText('f1 正文 A.txt')).toBeNull()
})

it.each(['授权有效','撤权'])('收起抽屉后切到另一根的同名条目，迟到的前一根请求不能接手（%s）', async access => {
  const {b,release} = await selectWithoutPreview('收起',true)
  fireEvent.keyDown(b,{key:'ArrowLeft'})
  fireEvent.keyDown(document.activeElement!,{key:'ArrowDown'})
  fireEvent.keyDown(document.activeElement!,{key:'ArrowRight'})
  const other = screen.getAllByTitle('A.txt')[1]!
  if (document.activeElement !== other) fireEvent.keyDown(document.activeElement!,{key:'ArrowDown'})
  expect(document.activeElement).toBe(other)
  const original = send.getMockImplementation()!
  let resume!: () => void
  const waiting = new Promise<void>(r=>{resume = r})
  send.mockImplementation(async (cmd,args) => {
    if (cmd === 'hub_target_resolve') await waiting
    return original(cmd,args)
  })
  fireEvent.keyDown(other,{key:'Enter'})
  expect(calls('target_resolve').at(-1)![1]).toMatchObject({query:{folderId:'f2',selector:{by:'entry',relPath:['A.txt']}}})
  await act(async () => {
    if (access === '撤权') window.dispatchEvent(new Event('folderweave-hub-roots-changed'))
    release()
    resume()
  })
  expect(calls()).toHaveLength(access === '撤权' ? 0 : 1)
  if (access === '授权有效') expect(calls()[0]![1]).toMatchObject({query:{folderId:'f2',stableId:'f2-A.txt'}})
  expect(screen.queryByText('f1 正文 A.txt')).toBeNull()
})
