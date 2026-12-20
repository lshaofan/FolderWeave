// @vitest-environment jsdom
import { act, cleanup, fireEvent, render, screen, waitFor, within } from '@testing-library/react'
import { afterEach, expect, it, vi } from 'vitest'
import { invoke } from '@tauri-apps/api/core'
import catalog from '../../tests/catalog-v1.json'
import fileReview from '../../tests/file-review-v1.json'
import { CatalogPage } from './CatalogPage'

vi.mock('@tauri-apps/api/core', () => ({invoke: vi.fn()}))
const request = vi.mocked(invoke)
afterEach(() => {cleanup(); request.mockReset()})
const params = {session:'s',cursor:'root',language:'zh' as const,onDirty:vi.fn(),onBusy:vi.fn(),onExpired:vi.fn(),onClose:vi.fn()}
const tag = {id:'a',name:'待签署',icon:'flag',color:'#4559ad',parentId:null,count:0}
const panel = {data:{scope:'project',version:1,projectId:'owner',revision:'base',canSave:true,tags:[tag],fields:[],templates:[],assignments:[]},projects:[]}

it('explains a workspace property read conflict and switches back to project scope without a retry', async () => {
  request.mockImplementation(async (name, args) => {
    if (name === 'catalog_read') return catalog
    if (name !== 'metadata_current') return
    if ((args as { scope: string }).scope === 'space') throw { code: 'RECONNECT_CONFLICT' }
    return panel
  })
  render(<CatalogPage {...params}/>)
  const scope = await screen.findByLabelText('配置范围') as HTMLSelectElement
  await screen.findByLabelText('勾选标签 待签署')
  fireEvent.change(scope, { target: { value: 'space' } })
  const notice = await screen.findByRole('alert')
  expect(notice.textContent).toContain('双方原值已保留')
  expect(within(notice).queryByRole('button', { name: '重新载入' })).toBeNull()
  fireEvent.click(within(notice).getByRole('button', { name: '切回项目范围' }))
  expect(scope.value).toBe('project')
  await screen.findByLabelText('勾选标签 待签署')
  expect(screen.queryByRole('alert')).toBeNull()
  expect(request.mock.calls.filter(([name, args]) => name === 'metadata_current'
    && (args as { scope: string }).scope === 'space')).toHaveLength(1)
})

it('blocks another write after a workspace property conflict and lets the user discard the draft and return to project scope', async () => {
  const { default: fixture } = await import('../../tests/metadata-v1.json')
  let catalogRevision = '1'
  const record = { ...catalog.records[1]!, id: fixture.edit.action.recordIds[0] }
  request.mockImplementation(async (name, args) => {
    if (name === 'catalog_read') return { revision: catalogRevision, records: [record] }
    if (name === 'metadata_current') return { data: { ...fixture.view, scope: (args as { scope: string }).scope }, projects: [] }
    if (name === 'metadata_apply') throw { code: 'RECONNECT_CONFLICT' }
  })
  render(<CatalogPage {...params} language="en"/>)
  const scope = await screen.findByLabelText('Scope') as HTMLSelectElement
  fireEvent.change(scope, { target: { value: 'space' } })
  fireEvent.click(await screen.findByLabelText('方案 / 合同.pdf'))
  fireEvent.click(await screen.findByRole('button', { name: 'Properties' }))
  fireEvent.change(await screen.findByLabelText('签约金额'), { target: { value: '125.90' } })
  fireEvent.click(screen.getByRole('button', { name: 'Apply properties' }))
  expect((await screen.findByRole('alert')).textContent).toContain('Both original values were kept')
  expect(screen.getByRole('button', { name: 'Apply properties' }).matches(':disabled')).toBe(true)
  catalogRevision = '2'
  await act(async () => { window.dispatchEvent(new Event('folderweave-catalog')) })
  const notice = screen.getByRole('alert')
  expect(notice.textContent).toContain('Both original values were kept')
  expect(within(notice).queryByRole('button', { name: 'Reload' })).toBeNull()
  fireEvent.click(within(notice).getByRole('button', { name: 'Discard changes and switch to project scope' }))
  expect(scope.value).toBe('project')
  expect(screen.queryByDisplayValue('125.90')).toBeNull()
  expect(request.mock.calls.filter(([name]) => name === 'metadata_apply')).toHaveLength(1)
})

it('keeps file review closed until the folder has a project', async () => {
  request.mockImplementation(async command => command === 'catalog_read' ? catalog : { data: null, projects: [] })
  render(<CatalogPage {...params} fileReview/>)
  await screen.findByRole('checkbox', { name: '方案 / 合同.pdf' })
  expect(screen.queryByRole('button', { name: '复核文件变化' })).toBeNull()
  expect(request.mock.calls.some(([name]) => name === 'file_review')).toBe(false)
})

it('opens file review from the catalog and reconnects only a confirmed source and eligible target', async () => {
  let view = fileReview.view
  let finishCatalog!: (value: unknown) => void
  const refreshedCatalog = new Promise(resolve => { finishCatalog = resolve })
  let reconnected = false
  request.mockImplementation(async command => {
    if (command === 'catalog_read') return reconnected ? refreshedCatalog : catalog
    if (command === 'metadata_current') return panel
    if (command === 'file_review') return view
    if (command === 'file_reconnect') {
      reconnected = true
      window.dispatchEvent(new CustomEvent('folderweave-change', { detail: { kind: 'project', tabId: 'tab', layoutKey: 'layout' } }))
      view = { ...view, revision: 'after', items: view.items.filter(item => item.id !== 'new').map(item =>
        item.id === 'old' ? { ...item, state: 'present', available: true } : item),
        history: [...view.history, { from: ['合同.txt'], to: ['合同.txt'], kind: 'reconnected' }] }
    }
  })
  render(<CatalogPage {...params} fileReview tabId="tab" layoutKey="layout"/>)
  fireEvent.click(await screen.findByRole('button', { name: '复核文件变化' }))
  const review = await screen.findByRole('region', { name: '复核文件变化' })
  expect(request).toHaveBeenCalledWith('file_review', { version: 1, session: 's', cursor: 'root' })
  expect(screen.queryByRole('region', { name: '目录与属性' })).toBeNull()
  const old = within(await within(review).findByText('原件已被替换')).getByText('原件已被替换')
  fireEvent.click(within(old.closest('li')!).getByRole('button', { name: '选择重连' }))
  expect(await screen.findByRole('heading', { name: '重连文件记录' })).toBeTruthy()
  expect(screen.queryByRole('radio', { name: /链接.txt|prior/ })).toBeNull()
  fireEvent.click(screen.getByRole('radio', { name: /合同.txt/ }))
  expect(within(screen.getByRole('region', { name: '核对重连位置' })).getAllByText('合同.txt')).toHaveLength(2)
  expect(request.mock.calls.some(([name]) => name === 'file_reconnect')).toBe(false)
  fireEvent.click(screen.getByRole('button', { name: '确认重连' }))
  await screen.findByText('已重连文件记录')
  expect(request).toHaveBeenCalledWith('file_reconnect', { ...fileReview.request, cursor: 'root' })
  fireEvent.click(screen.getByRole('button', { name: '返回目录与属性' }))
  const opener = await screen.findByRole('button', { name: '复核文件变化' })
  await waitFor(() => expect(document.activeElement).toBe(opener))
  expect(screen.queryByRole('checkbox', { name: '方案 / 合同.pdf' })).toBeNull()
  await act(async () => finishCatalog({ revision: '2', records: [{ ...catalog.records[1]!, path: ['重连后.pdf'] }] }))
  expect(await screen.findByRole('checkbox', { name: '重连后.pdf' })).toBeTruthy()
})

it('compares two available independent files on request and explains the size limit', async () => {
  let limit = true
  request.mockImplementation(async command => {
    if (command === 'catalog_read') return catalog
    if (command === 'metadata_current') return panel
    if (command === 'file_review') return { ...fileReview.view, canReconnect: false }
    if (command === 'file_compare') {
      if (limit) throw { code: 'COMPARE_LIMIT' }
      return fileReview.comparison
    }
  })
  render(<CatalogPage {...params} fileReview language="en"/>)
  fireEvent.click(await screen.findByRole('button', { name: 'Review file changes' }))
  expect(await screen.findByText('You do not have permission to reconnect files.')).toBeTruthy()
  expect(screen.queryByRole('button', { name: 'Choose reconnect target' })).toBeNull()
  fireEvent.click(screen.getByRole('button', { name: 'Compare file contents' }))
  expect(screen.queryByRole('checkbox', { name: /链接.txt|prior/ })).toBeNull()
  fireEvent.click(screen.getByRole('checkbox', { name: /合同.txt/ }))
  const compare = screen.getByRole('button', { name: 'Compare selected files' })
  expect(compare.matches(':disabled')).toBe(true)
  fireEvent.click(screen.getByRole('checkbox', { name: /草稿.txt/ }))
  expect(request.mock.calls.some(([name]) => name === 'file_compare')).toBe(false)
  fireEvent.click(compare)
  expect((await screen.findByRole('alert')).textContent).toContain('64 MiB')
  limit = false
  fireEvent.click(compare)
  expect(await screen.findByText('The contents match. Both file identities are kept.')).toBeTruthy()
  expect(request).toHaveBeenCalledWith('file_compare', { ...fileReview.request, cursor: 'root', source: 'new', target: 'other' })
  expect(request.mock.calls.some(([name]) => name === 'file_reconnect')).toBe(false)
})
it('tracks selection by stable ID across rename and releases a directory subscription on exit',async()=>{
  let next=catalog
  request.mockImplementation(async name=>name==='catalog_read'?next:name==='metadata_current'?panel:null)
  const page=render(<CatalogPage {...params} />)
  fireEvent.click(await screen.findByRole('checkbox',{name:'方案 / 合同.pdf'}))
  next={revision:'2',records:[{...catalog.records[1]!,path:['归档.pdf']}]}
  act(()=>{window.dispatchEvent(new Event('folderweave-catalog'))})
  expect((await screen.findByRole('checkbox',{name:'归档.pdf'}) as HTMLInputElement).checked).toBe(true)
  expect(request.mock.calls.find(([name])=>name==='metadata_apply')).toBeUndefined()
  page.unmount()
  await waitFor(()=>expect(request).toHaveBeenCalledWith('catalog_cancel',{session:'s',cursor:'root'}))
})

it('asks before applying workspace tags to the exact selected records',async()=>{
  const applied:unknown[]=[]
  request.mockImplementation(async (name,args)=>{
    if(name==='catalog_read')return catalog
    if(name==='metadata_current')return {...panel,data:{...panel.data,scope:(args as {scope:string}).scope}}
    if(name==='metadata_apply'){
      applied.push(args)
      if(applied.length===1)throw {code:'CONFIRM_METADATA'}
      return {...panel,data:{...panel.data,scope:'space',revision:'next'}}
    }
  })
  render(<CatalogPage {...params}/>)
  fireEvent.change(await screen.findByLabelText('配置范围'),{target:{value:'space'}})
  fireEvent.click(await screen.findByLabelText('选择本页'))
  fireEvent.click(await screen.findByLabelText('勾选标签 待签署'))
  fireEvent.click(screen.getByRole('button',{name:'添加'}))
  await screen.findByText('核对修改范围 · 2')
  expect(screen.getByRole('alert').textContent).toContain('方案 / 合同.pdf')
  fireEvent.click(await screen.findByRole('button',{name:'确认继续'}))
  await screen.findByText('已保存')
  expect(applied).toEqual([false,true].map(confirmed=>({session:'s',cursor:'root',catalogRevision:'1',
    edit:{scope:'space',version:1,revision:'base',confirmed,action:{op:'tag',tagIds:['a'],recordIds:catalog.records.map(r=>r.id),remove:false}}})))
})

it('applies a template without rounding decimal text or overwriting unchanged fields',async()=>{
  const {default:fixture}=await import('../../tests/metadata-v1.json')
  const item={...catalog.records[1]!,id:fixture.edit.action.recordIds[0]}
  const data={...fixture.view,revision:'before',assignments:[]}
  request.mockImplementation(async name=>name==='catalog_read'?{revision:'1',records:[item]}:
    name==='metadata_apply'?{data:fixture.view,projects:[]}:{data,projects:[]})
  render(<CatalogPage {...params}/>)
  fireEvent.click(await screen.findByLabelText('方案 / 合同.pdf'))
  fireEvent.click(await screen.findByRole('button',{name:'属性'}))
  fireEvent.change(screen.getByLabelText('使用模板'),{target:{value:fixture.view.templates[0]!.id}})
  fireEvent.change(screen.getByLabelText('签约金额'),{target:{value:'1234567891234567.89'}})
  fireEvent.click(screen.getByRole('button',{name:'应用属性'}))
  await screen.findByText('已保存')
  expect(request).toHaveBeenCalledWith('metadata_apply',{session:'s',cursor:'root',catalogRevision:'1',edit:fixture.edit})
})

it('blocks an in-progress batch if a selected record disappears',async()=>{
  const {default:fixture}=await import('../../tests/metadata-v1.json')
  let next=catalog
  request.mockImplementation(async name=>name==='catalog_read'?next:{data:{...fixture.view,assignments:[]},projects:[]})
  render(<CatalogPage {...params}/>)
  await screen.findByLabelText('方案 / 合同.pdf')
  fireEvent.click(screen.getByLabelText('选择本页'))
  fireEvent.click(screen.getByRole('button',{name:'属性'}))
  fireEvent.change(screen.getByLabelText('签约金额'),{target:{value:'125.90'}})
  next={revision:'2',records:[catalog.records[0]!]}
  act(()=>{window.dispatchEvent(new Event('folderweave-catalog'))})
  await screen.findByRole('alert')
  expect(screen.getByRole('button',{name:'应用属性'}).matches(':disabled')).toBe(true)
  expect(request.mock.calls.some(([name])=>name==='metadata_apply')).toBe(false)
})

it('removes stale paths immediately on a global ignore change or loss of access',async()=>{
  let failed=false
  request.mockImplementation(async name=>{
    if(name!=='catalog_read')return panel
    if(failed)throw {code:'STALE_PAGE'}
    return catalog
  })
  render(<CatalogPage {...params}/>)
  await screen.findByLabelText('方案 / 合同.pdf')
  failed=true
  act(()=>{window.dispatchEvent(new CustomEvent('folderweave-change',{detail:{layoutKey:'',kind:'rules'}}))})
  expect(screen.queryByLabelText('方案 / 合同.pdf')).toBeNull()
  await screen.findByRole('alert')
})

it('previews the full space impact before merging and can restore the last merge',async()=>{
  const other={...tag,name:'已核对',id:'b'}
  const initial={...panel.data,scope:'space',tags:[{...tag,affectedProjects:2,affectedRecords:13},other]}
  const merged={...initial,revision:'merged',tags:[other],canUndoMerge:true,undoMergePreview:{source:tag.name,into:'b',affectedProjects:2,affectedRecords:13}}
  const actions:unknown[]=[]
  request.mockImplementation(async(name,args)=>{
    if(name==='catalog_read')return catalog
    if(name==='metadata_apply'){
      actions.push((args as {edit:unknown}).edit)
      return {data:actions.length===1?merged:initial,projects:[]}
    }
    return {data:initial,projects:[]}
  })
  render(<CatalogPage {...params}/>)
  fireEvent.change(await screen.findByLabelText('配置范围'),{target:{value:'space'}})
  fireEvent.click(await screen.findByLabelText('勾选标签 待签署'))
  fireEvent.click(screen.getByRole('button',{name:'合并'}))
  fireEvent.change(screen.getByLabelText('合并到'),{target:{value:'b'}})
  fireEvent.click(screen.getByRole('button',{name:'保存'}))
  await screen.findByText(/2 个项目.*13 条记录/)
  expect(actions).toHaveLength(0)
  fireEvent.click(screen.getByRole('button',{name:'确认继续'}))
  fireEvent.click(await screen.findByRole('button',{name:'撤销上次合并'}))
  await screen.findByText(/2 个项目.*13 条记录/)
  fireEvent.click(screen.getByRole('button',{name:'确认继续'}))
  await screen.findByLabelText('勾选标签 待签署')
  expect(actions).toEqual([{version:1,revision:'base',scope:'space',confirmed:true,action:{op:'mergeTag',id:'a',into:'b'}},
    {version:1,revision:'merged',scope:'space',confirmed:true,action:{op:'undoMerge'}}])
})

it('confirms and restores a saved batch within its original scope',async()=>{
  const edits:unknown[]=[]
  request.mockImplementation(async (name,args)=>{
    if(name==='catalog_read')return catalog
    if(name==='metadata_apply'){edits.push(args);return panel}
    return {...panel,data:{...panel.data,canUndoBatch:true,
      undoBatchPreview:{recordIds:catalog.records.map(row=>row.id),tagIds:['a'],fieldIds:[]}}}
  })
  render(<CatalogPage {...params}/>)
  fireEvent.click(await screen.findByRole('button',{name:'撤销上次批量修改'}))
  const dialog=screen.getByRole('alert')
  expect(dialog.textContent).toContain('待签署')
  expect(dialog.textContent).toContain('方案 / 合同.pdf')
  expect(edits).toHaveLength(0)
  fireEvent.click(screen.getByRole('button',{name:'确认继续'}))
  await screen.findByText('已保存')
  expect(edits).toEqual([{session:'s',cursor:'root',catalogRevision:'1',
    edit:{version:1,revision:'base',scope:'project',confirmed:true,action:{op:'undoBatch'}}}])
})

it('keeps a selected record when saving supersedes a background scan before a rename',async()=>{
  let reads=0
  let cancel!: (reason:unknown)=>void
  const inFlight=new Promise((_,reject)=>{cancel=reject})
  const item=catalog.records[1]!
  request.mockImplementation(async name=>{
    if(name==='catalog_read'){
      if(++reads===1)return catalog
      if(reads===2)return inFlight
      return {revision:'2',records:[{...item,path:['归档.pdf']}]}
    }
    if(name==='metadata_apply'){
      cancel({code:'CANCELLED'})
      return {data:{...panel.data,revision:'saved',assignments:[{recordId:item.id,tagIds:[tag.id],values:{}}]},projects:[]}
    }
    return panel
  })
  render(<CatalogPage {...params}/>)
  fireEvent.click(await screen.findByLabelText('方案 / 合同.pdf'))
  fireEvent.click(await screen.findByLabelText('勾选标签 待签署'))
  act(()=>{window.dispatchEvent(new Event('folderweave-catalog'))})
  expect(reads).toBe(2)
  fireEvent.click(screen.getByRole('button',{name:'添加'}))
  const renamed=await screen.findByLabelText('归档.pdf') as HTMLInputElement
  expect(renamed.closest('label')?.textContent).toContain('待签署')
  expect(renamed.checked).toBe(true)
  expect(screen.queryByRole('alert')).toBeNull()
})

it('hides paths on a real disconnect and waits for a fresh directory before enabling editing',async()=>{
  let disconnected=false
  request.mockImplementation(async name=>{
    if(name!=='catalog_read')return panel
    if(disconnected)throw {code:'VOLUME_OFFLINE'}
    return catalog
  })
  render(<CatalogPage {...params}/>)
  fireEvent.click(await screen.findByLabelText('方案 / 合同.pdf'))
  disconnected=true
  act(()=>{window.dispatchEvent(new Event('folderweave-catalog'))})
  await screen.findByText('无法核对目录，请检查连接后重新扫描。')
  expect(screen.queryByLabelText('方案 / 合同.pdf')).toBeNull()
  expect(screen.getByRole('button',{name:'创建标签'}).matches(':disabled')).toBe(true)
  disconnected=false
  fireEvent.click(screen.getByRole('button',{name:'重新扫描'}))
  const restored=await screen.findByLabelText('方案 / 合同.pdf') as HTMLInputElement
  expect(restored.checked).toBe(false)
  expect(screen.queryByRole('alert')).toBeNull()
})

it('opens the original file workflow only on demand in an initialized project',async()=>{
  request.mockImplementation(async name=>name==='catalog_read'?catalog:name==='metadata_current'?panel:name==='file_review'?fileReview.view:name==='rename_history'?{version:1,canRename:true,operations:[]}:null)
  render(<CatalogPage {...params} rename manage versions/>)
  await screen.findByRole('button',{name:'版本组'})
  expect(request.mock.calls.some(([name])=>name==='rename_history')).toBe(false)
  fireEvent.click(screen.getByRole('button',{name:'文件改名'}))
  await waitFor(()=>expect(request).toHaveBeenCalledWith('rename_history',{version:1,session:'s',cursor:'root'}))
})
