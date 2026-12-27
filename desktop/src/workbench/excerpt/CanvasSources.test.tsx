// @vitest-environment jsdom
import { act, cleanup, fireEvent, screen, waitFor } from '@testing-library/react'
import { afterEach, expect, it, vi } from 'vitest'
import { fixture, send, click, change } from '../canvasFixture'
import type { HubState } from '../../bridge/hub'
vi.mock('@tauri-apps/api/core', () => ({ invoke: vi.fn() }))
afterEach(() => {
  cleanup()
  send.mockReset()
  vi.restoreAllMocks()
})
const calls = (op: string) => send.mock.calls.filter(([cmd]) => cmd === op).map(([, args]) => args)
const version = 'a'.repeat(64)
const proof = {
  spaceId: 's',
  projectId: 'p',
  folderId: 'f1',
  kind: 'file',
  stableId: 'obj-f1',
  catalogRevision: 'c1',
}
const anchor = { type: 'codeLineRange', startLine: 2, endLine: 2 }
const card = { id: 'c', title: '缓存标题', content: '缓存正文', x: 30, y: 20, color: '', createdAt: 1 }
const reply = {
  folderId: 'f1',
  relPath: ['合同.txt'],
  name: '合同.txt',
  kind: 'text',
  ext: 'txt',
  text: '开头\n原始正文\n结尾',
  warnings: [],
  sourceVersion: version,
  pages: [],
  rows: [],
  archiveEntries: [],
  sizeBytes: 18,
}
async function setup(kind = '', mode: 'organize' | 'manage' = 'organize') {
  const { mount } = fixture()
  const original = send.getMockImplementation()!
  let state = (await original('hub_state_read', {})) as HubState
  const project = state.projects[0]!
  state.knowledgePages = ['技术规范', '技术规范'].map((title, i) => ({
    title,
    id: 'k' + i,
    icon: 'file-text',
    content: '第' + i + '篇',
    version: 1,
    parentId: null,
    cover: null,
    trashedAt: null,
    favorite: false,
    versions: [],
    createdAt: 1,
    updatedAt: 1,
  }))
  if (kind) project.canvasMeta!.freeCards = [{ ...card, kind: kind as 'knowledge', refKnowledgeId: 'k1' }]
  const control = { version, status: 'current', hold: undefined as Promise<void> | undefined }
  send.mockImplementation(async (cmd, args) => {
    if (cmd === 'hub_state_read' || cmd === 'hub_project_touch') return state
    if (cmd === 'hub_knowledge_draft_read') return { drafts: [] }
    if (cmd === 'hub_knowledge_upsert') {
      const { input } = args as { input: { id: string; title: string } }
      state = {
        ...state,
        revision: state.revision + 1,
        knowledgePageId: input.id,
        knowledgePages: state.knowledgePages.map((p) => (p.id === input.id ? { ...p, ...input } : p)),
      }
      return state
    }
    if (cmd === 'hub_project_canvas_meta_save') {
      const { canvasMeta } = args as { canvasMeta: HubState['projects'][number]['canvasMeta'] }
      state = structuredClone(state)
      state.projects[0]!.canvasMeta = canvasMeta!
      state.revision++
      return state
    }
    if (cmd === 'hub_transfer_history') return []
    if (cmd === 'hub_target_resolve') return { ...proof, relPath: reply.relPath, revision: state.revision }
    if (cmd === 'hub_project_file_preview') return { ...reply, sourceVersion: control.version }
    if (cmd === 'hub_excerpt_read') {
      await control.hold
      return {
        status: control.status,
        target: { ...proof, revision: state.revision, relPath: reply.relPath },
        anchor,
        excerpt: '原始正文',
        capturedAt: 10,
        capturedVersion: version,
        sourceVersion: version,
        sha256: version,
      }
    }
    if (cmd === 'hub_excerpt_pin') {
      const { input } = args as { input: { cardId: string } }
      state = structuredClone(state)
      state.projects[0]!.canvasMeta!.freeCards.push({ ...card, id: input.cardId, kind: 'excerpt' as 'knowledge' })
      state.revision++
      return state
    }
    return original(cmd, args)
  })
  await mount(mode)
  return { state, control }
}
it('只从实际同名知识页读取卡片并在保留画布的侧栏编辑原 ID', async () => {
  await setup('knowledge')
  expect(document.body.textContent).not.toMatch(/缓存正文|缓存标题/)
  fireEvent.click(screen.getByText('第1篇'))
  await screen.findByLabelText('页面标题')
  expect(document.querySelector('.hub-pcanvas-stage')).toBeTruthy()
  change('页面标题', '修订规范')
  click('保存')
  await waitFor(() =>
    expect(calls('hub_knowledge_upsert')[0]).toMatchObject({
      input: { id: 'k1', title: '修订规范' },
      guard: { expectedRevision: 1 },
    }),
  )
  click('关闭知识侧栏')
  await waitFor(() => expect(screen.queryByLabelText('页面标题')).toBeNull())
  expect(screen.getByText('修订规范')).toBeTruthy()
})
it('有凭据的预览按行钉摘录，回跳重新核实同一稳定 ID 和正文版本', async () => {
  await setup()
  fireEvent.click(document.querySelector('[data-canvas-node-key="node:f1::合同.txt"] .hub-pcanvas-node-pill')!)
  fireEvent.click(await screen.findByRole('button', { name: '摘录到画布' }))
  change('开始行', '2')
  change('结束行', '2')
  click('钉到画布')
  await waitFor(() =>
    expect(calls('hub_excerpt_pin')[0]).toMatchObject({
      input: {
        projectId: 'p',
        source: proof,
        sourceVersion: version,
        anchor,
        excerpt: '原始正文',
        cardId: expect.any(String),
      },
      guard: { spaceId: 's', expectedRevision: 1 },
    }),
  )
  fireEvent.click(await screen.findByRole('button', { name: '回到来源' }))
  await waitFor(() => expect(document.querySelector('mark')?.textContent).toContain('原始正文'))
  expect(calls('hub_project_file_preview').at(-1)).toMatchObject({
    proof: { stableId: 'obj-f1', catalogRevision: 'c1', expectedRevision: 2 },
  })
})
it('核实后原件换版拒绝高亮，撤权后隐藏所有历史内容', async () => {
  const { control } = await setup('excerpt')
  control.version = 'b'.repeat(64)
  fireEvent.click(await screen.findByRole('button', { name: '回到来源' }))
  await screen.findByText(/来源已变化/)
  expect(document.querySelector('mark')).toBeNull()
  control.status = 'unavailable'
  await act(async () => {
    window.dispatchEvent(new Event('folderweave-hub-roots-changed'))
  })
  await waitFor(() => expect(document.body.textContent).not.toMatch(/原始正文|缓存正文|缓存标题/))
})
it('同名知识页面从列表拖入，仅真实空白落点按 ID 建卡，不接管按钮或外部伪造拖放', async () => {
  await setup()
  const stage = document.querySelector('.hub-pcanvas-stage')!
  fireEvent.contextMenu(stage, { clientX: 240, clientY: 140 })
  fireEvent.click(await screen.findByText('知识库页面…'))
  const row = screen.getByText('第1篇').closest('button')!
  const store = new Map<string, string>()
  const dataTransfer = {
    setData: (k: string, v: string) => store.set(k, v),
    getData: (k: string) => store.get(k),
    effectAllowed: '',
    dropEffect: '',
  }
  expect(fireEvent.dragOver(stage, { dataTransfer })).toBe(true)
  fireEvent.dragStart(row, { dataTransfer })
  expect(fireEvent.dragOver(screen.getByLabelText('放大'), { dataTransfer })).toBe(true)
  expect(fireEvent.dragOver(stage, { dataTransfer })).toBe(false)
  expect(dataTransfer.dropEffect).toBe('link')
  const event = new MouseEvent('drop', { clientX: 180, clientY: 210, bubbles: true, cancelable: true })
  Object.defineProperty(event, 'dataTransfer', { value: dataTransfer })
  fireEvent(stage, event)
  await waitFor(() =>
    expect(calls('hub_project_canvas_meta_save')[0]).toMatchObject({
      canvasMeta: { freeCards: [{ kind: 'knowledge', refKnowledgeId: 'k1', title: '', content: '' }] },
    }),
  )
})
it('从抽屉划选一行中的部分文字，提交实际选区', async () => {
  await setup()
  fireEvent.click(document.querySelector('[data-canvas-node-key="node:f1::合同.txt"] .hub-pcanvas-node-pill')!)
  const button = await screen.findByRole('button', { name: '摘录到画布' })
  const text = document.querySelector('.hub-preview-text-pre')!.firstChild!
  const range = document.createRange()
  range.setStart(text, 5)
  range.setEnd(text, 7)
  const selection = window.getSelection()!
  selection.removeAllRanges()
  selection.addRange(range)
  fireEvent.mouseDown(button)
  fireEvent.click(button, { detail: 1 })
  click('钉到画布')
  await waitFor(() =>
    expect(calls('hub_excerpt_pin')[0]).toMatchObject({ input: { anchor, excerpt: '正文', textOffset: 2 } }),
  )
})
it('撤权时丢弃在途的原件核实，迟到成功也不得打开正文', async () => {
  const { control } = await setup('excerpt')
  const go = await screen.findByRole('button', { name: '回到来源' })
  let release!: () => void
  control.hold = new Promise<void>((resolve) => {
    release = resolve
  })
  fireEvent.click(go)
  control.status = 'unavailable'
  await act(async () => {
    window.dispatchEvent(new Event('folderweave-hub-roots-changed'))
  })
  expect(document.body.textContent).not.toMatch(/原始正文/)
  await act(async () => {
    release()
  })
  expect(calls('hub_project_file_preview')).toHaveLength(0)
  expect(document.body.textContent).not.toMatch(/原始正文/)
})
it('大图裁剪图仍在读取时撤权，迟到图片不能回到抽屉或画布', async () => {
  const { state } = await setup()
  const original = send.getMockImplementation()!
  let release!: () => void
  const hold = new Promise<void>((resolve) => {
    release = resolve
  })
  send.mockImplementation(async (cmd, args) => {
    if (cmd === 'hub_project_file_preview')
      return { ...reply, kind: 'image', ext: 'png', text: null, streamUrl: 'fwpreview://localhost/file' }
    if (cmd === 'hub_excerpt_image') {
      await hold
      return { imageDataUrl: 'data:image/png;base64,AAAA' }
    }
    return original(cmd, args)
  })
  fireEvent.click(document.querySelector('[data-canvas-node-key="node:f1::合同.txt"] .hub-pcanvas-node-pill')!)
  fireEvent.click(await screen.findByRole('button', { name: '摘录到画布' }))
  expect(calls('hub_excerpt_image')).toHaveLength(1)
  state.projects[0]!.folders = state.projects[0]!.folders.filter((f) => f.id !== 'f1')
  state.revision++
  await act(async () => {
    window.dispatchEvent(new Event('folderweave-hub-roots-changed'))
  })
  await act(async () => {
    release()
  })
  expect(document.querySelector('.excerpt-panel')).toBeNull()
  expect(document.body.innerHTML).not.toContain('data:image/png;base64,AAAA')
  expect(calls('hub_excerpt_pin')).toHaveLength(0)
})

it('本窗先建便笺再钉选，连续撤销和重做只用画布快照，保留原始摘录 ID', async () => {
  await setup('', 'manage')
  await act(async () => {
    fireEvent.doubleClick(document.querySelector('.hub-pcanvas-stage')!, { clientX: 205, clientY: 175, detail: 2 })
  })
  expect(document.querySelector('.hub-free-card--note')).not.toBeNull()
  fireEvent.click(document.querySelector('[data-canvas-node-key="node:f1::合同.txt"] .hub-pcanvas-node-pill')!)
  fireEvent.click(await screen.findByRole('button', { name: '摘录到画布' }))
  change('开始行', '2')
  change('结束行', '2')
  click('钉到画布')
  await screen.findByRole('button', { name: '回到来源' })
  const key = async (redo = false) =>
    act(async () => {
      fireEvent.keyDown(window, { key: 'z', ctrlKey: true, shiftKey: redo })
    })
  await key()
  expect(calls('hub_transfer_history')).toHaveLength(0)
  expect(document.querySelector('.hub-free-card--excerpt')).toBeNull()
  expect(document.querySelector('.hub-free-card--note')).not.toBeNull()
  await key()
  expect(document.querySelector('.hub-free-card--note')).toBeNull()
  await key(true)
  expect(document.querySelector('.hub-free-card--note')).not.toBeNull()
  await key(true)
  await screen.findByRole('button', { name: '回到来源' })
  expect(calls('hub_excerpt_pin')).toHaveLength(1)
  const { input } = calls('hub_excerpt_pin')[0] as { input: { cardId: string } }
  expect(calls('hub_project_canvas_meta_save').at(-1)).toMatchObject({
    canvasMeta: { freeCards: [{ kind: 'note' }, { kind: 'excerpt', id: input.cardId }] },
    guard: { expectedRevision: 6 },
  })
  expect(calls('hub_transfer_history')).toHaveLength(0)
})

it.each([
  ['audio', 'mp3'],
  ['audio', 'aac'],
  ['video', 'webm'],
])('%s %s 保留播放器，不提供无法核验的区间摘录', async (kind, ext) => {
  await setup()
  const original = send.getMockImplementation()!
  send.mockImplementation(async (cmd, args) =>
    cmd === 'hub_project_file_preview'
      ? { ...reply, kind, ext, text: null, streamUrl: 'fwpreview://localhost/clip' }
      : original(cmd, args),
  )
  fireEvent.click(document.querySelector('[data-canvas-node-key="node:f1::合同.txt"] .hub-pcanvas-node-pill')!)
  await waitFor(() => expect(document.querySelector('.hub-preview-drawer ' + kind + '[controls]')).not.toBeNull())
  expect(screen.queryByRole('button', { name: '摘录到画布' })).toBeNull()
  expect(screen.getByText('此格式暂不支持区间摘录。')).toBeTruthy()
  expect(calls('hub_excerpt_pin')).toHaveLength(0)
})

it.each(['doc','wps','ofd','ppt','dps','xls','et'])('空格打开 %s 后将实际翻到的页或表格带到摘录', async ext => {
  await setup()
  const prior = send.getMockImplementation()!
  const table = ['xls', 'et'].includes(ext)
  const slide = ['ppt', 'dps'].includes(ext)
  send.mockImplementation(async (cmd, args) => cmd === 'hub_project_file_preview'
    ? { ...reply, ext, kind:table ? 'table' : 'document', text:null,
      pages: table ? [] : [{page:1,text:'首页'}, {page:2,text:'核对第二页'}],
      sheets: table ? ['汇总','核定明细'].map(name => ({ name, totalRows:2, rows:[['甲','金额'],['乙',name+'第二项']], truncated:false,
        frozenRows:1, frozenColumns:1, charts:[] })) : [],
    }
    : prior(cmd,args))
  const node = document.querySelector('[data-canvas-node-key="node:f1::合同.txt"] .hub-pcanvas-node-pill')!
  fireEvent.keyDown(node,{ key:' ', code:'Space' })
  const start = await screen.findByRole('button',{ name:'摘录到画布' })
  if (table) {
    fireEvent.click(screen.getByRole('tab',{name:/核定明细/}))
    fireEvent.click(screen.getByTitle('B2'))
  } else click(slide ? '下一张' : '下一页')
  fireEvent.click(start)
  click('钉到画布')
  const expected = table ? {type:'sheetCellRange',sheet:'核定明细',startCell:'B2',endCell:'B2'}
    : slide ? {type:'slideIndex',slide:2} : {type:'pdfPageRect',page:2,x:0,y:0,width:1,height:1}
  await waitFor(() => expect(calls('hub_excerpt_pin')[0]).toMatchObject({
    input:{anchor:expected,excerpt:table?'核定明细第二项':'核对第二页',source:proof,sourceVersion:version},
  }))
})

it.each(['doc','ppt'])('输入 %s 页码后未按 Enter 直接点击摘录，确认与提交均使用失焦跳转后的页', async ext => {
  await setup()
  const prior = send.getMockImplementation()!
  const slide = ext === 'ppt'
  send.mockImplementation(async (cmd,args) => cmd === 'hub_project_file_preview'
    ? { ...reply, ext, kind:'document', text:null, pages:[{page:1,text:'第一页'}, {page:2,text:'实际第二页'}] }
    : prior(cmd,args))
  fireEvent.keyDown(document.querySelector('[data-canvas-node-key="node:f1::合同.txt"] .hub-pcanvas-node-pill')!, {key:' ',code:'Space'})
  const start = await screen.findByRole('button', {name:'摘录到画布'})
  const page = screen.getByLabelText(slide ? '幻灯片':'页码')
  fireEvent.focus(page)
  fireEvent.change(page,{target:{value:'2'}})
  fireEvent.mouseDown(start)
  fireEvent.blur(page,{relatedTarget:start})
  expect(screen.getByText('实际第二页')).toBeTruthy()
  fireEvent.mouseUp(start)
  fireEvent.click(start,{detail:1})
  expect(screen.getByRole('dialog',{name:'摘录到画布'}).querySelector('mark')?.textContent).toBe('实际第二页')
  click('钉到画布')
  await waitFor(() => expect(calls('hub_excerpt_pin')[0]).toMatchObject({input:{
    anchor:slide ? {type:'slideIndex',slide:2} : {type:'pdfPageRect',page:2}, excerpt:'实际第二页',
  }}))
})

it('空格打开 DWG 后，按所选图层和布局附上截图，回跳用本次实件凭据复核', async () => {
  await setup()
  const prior=send.getMockImplementation()!
  const cad={format:'DWG',activeSpace:'model',background:'dark',
    layers:[{name:'墙线',visible:true},{name:'审图',visible:true}],
    entities:[
      {type:'line',space:'model',layer:'墙线',start:{x:0,y:0},end:{x:300,y:400}},
      {type:'line',space:'layout',layer:'墙线',start:{x:3,y:4},end:{x:6,y:8}},
      {type:'text',space:'layout',layer:'审图',position:{x:3,y:5},height:1,content:'审图甲'},
    ]}
  const imageDataUrl='data:image/png;base64,AAAA'
  const ctx=new Proxy({},{get:()=>vi.fn()})
  vi.spyOn(HTMLCanvasElement.prototype,'getContext').mockReturnValue(ctx as never)
  vi.spyOn(HTMLCanvasElement.prototype,'toDataURL').mockReturnValue(imageDataUrl)
  send.mockImplementation(async (cmd,args)=>{
    if(cmd==='hub_project_file_preview')return {...reply,ext:'dwg',kind:'cad',cad}
    if(cmd==='hub_excerpt_read'){
      const base=await prior(cmd,args)
      return {...base as object,...(calls('hub_excerpt_pin')[0] as {input:object}).input}
    }
    return prior(cmd,args)
  })
  fireEvent.keyDown(document.querySelector('[data-canvas-node-key="node:f1::合同.txt"] .hub-pcanvas-node-pill')!, {key:' ',code:'Space'})
  fireEvent.click(await screen.findByRole('button',{name:'布局'}))
  click('放大图纸')
  click('摘录到画布')
  change('定位图层','审图')
  change('X','3')
  change('Y','5')
  change('摘录说明','图纸批注')
  click('钉到画布')
  await waitFor(()=>expect(calls('hub_excerpt_pin')[0]).toMatchObject({
    input:{anchor:{type:'cadCoordLayer',space:'layout',layer:'审图',x:3,y:5,zoom:1.25},excerpt:'图纸批注',source:proof,sourceVersion:version,imageDataUrl},
    guard:{spaceId:'s',expectedRevision:1},
  }))
  fireEvent.click(await screen.findByRole('button',{name:'回到来源'}))
  const panel=await screen.findByRole('dialog',{name:'来源定位'})
  expect(panel.querySelector('canvas')?.dataset.cadSpace).toBe('layout')
  expect(panel.textContent).toContain('布局 · 审图 · 3, 5 · 1.25×')
  expect(calls('hub_project_file_preview').at(-1)).toMatchObject({proof:{stableId:'obj-f1',catalogRevision:'c1',expectedRevision:2}})
})
