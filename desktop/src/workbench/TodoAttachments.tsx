import { useLayoutEffect, useRef, useState } from 'react'
import { Folder, File } from 'lucide-react'
import { hubProjectFolderEntries, hubTargetResolve, type HubDirEntry, type HubResolvedTarget,
  type HubState, type HubTodo, type HubTodoInput } from '../bridge/hub'
import { hubFolderPage, folderPageSize, type FolderListing } from '../bridge/hubFolderPage'
import { transferRoots } from './transferRoots'

type Props = {
  session:string; state:HubState; todo:HubTodo; locked:boolean; zh:boolean
  save:(input:HubTodoInput)=>Promise<boolean>; locate:(file:HubResolvedTarget)=>void
}
const currentId=(file:HubResolvedTarget)=>file.currentStableId ?? file.stableId
type Path = { folderId:string; relPath:string[]; offset?:number; snapshotId?:string }

export function TodoAttachments({ session,state,todo,locked,zh,save,locate }:Props) {
  const [files,setFiles] = useState<Map<string,HubResolvedTarget | null>>(new Map())
  const [adding,add] = useState(false)
  const [path,setPath] = useState<Path>()
  const [listing,setListing] = useState<FolderListing>()
  const [selected,select] = useState<HubResolvedTarget>()
  const [error,fail] = useState('')
  const [loading,wait] = useState(false)
  const ticket = useRef(0)
  const project = state.projects.find(p=>p.id===todo.projectId)
  const roots = project?.folders.filter(f=>f.status==='available') ?? []
  const {path:caption} = transferRoots(state)
  const t = (a:string,b:string) => zh ? a : b
  const items = todo.attachments ?? []
  const {spaceId,revision} = state
  const projectId = project?.id
  const checking = items.some(file=>!files.has(file.stableId))
  function duplicate(target:HubResolvedTarget) {
    return items.some(file=>{
      if(file.folderId!==target.folderId) return false
      const known=files.get(file.stableId)
      return file.stableId===target.stableId || (known && currentId(known)===currentId(target))
    })
  }
  // 组件按工作台修订和授权代次重挂载。附件只按原编号核实，不按文件名补配。
  useLayoutEffect(()=>{
    let active=true
    async function resolve() {
      for (const file of todo.attachments ?? []) {
        let result:HubResolvedTarget|null=null
        if (file.spaceId===spaceId && file.projectId===projectId && file.kind==='file' &&
            project?.folders.some(f=>f.id===file.folderId && f.status==='available')) {
          try {
            result=await hubTargetResolve(session,{spaceId,projectId,folderId:file.folderId,kind:'file',
              expectedRevision:revision,selector:{by:'record',stableId:file.stableId}})
          } catch { /* 失联附件仍保留移除入口 */ }
        }
        if (!active) return
        setFiles(old=>new Map(old).set(file.stableId,result))
      }
    }
    void resolve()
    return ()=>{ active=false; ticket.current++ }
  },[session,spaceId,projectId,project,revision,todo.attachments])

  const reset = () => {
    ticket.current++
    wait(false); fail(''); select(undefined); setPath(undefined); setListing(undefined)
  }
  async function browse(next:Path) {
    reset()
    if (!projectId || !roots.some(f=>f.id===next.folderId)) return
    const current=ticket.current
    setPath(next); wait(true)
    try {
      const result = await hubFolderPage(session,{...next,projectId,spaceId,expectedRevision:revision,
        groupBy:'none',showHidden:false},()=>hubProjectFolderEntries(session,projectId,next.folderId,next.relPath))
      if (ticket.current!==current) return
      if (result.folderId!==next.folderId || JSON.stringify(result.relPath)!==JSON.stringify(next.relPath) ||
          result.entries.some(row=>JSON.stringify(row.relPath)!==JSON.stringify([...next.relPath,row.name]))) throw Error()
      setListing(result)
    } catch {
      if (ticket.current===current) {reset();fail(t('无法核实目录，请重新选择。','Cannot verify this folder. Choose it again.'))}
    } finally {if (ticket.current===current) wait(false)}
  }

  async function choose(row:HubDirEntry) {
    if (!projectId || !path || locked) return
    if (row.kind==='folder') return browse({folderId:path.folderId,relPath:row.relPath})
    const current=++ticket.current
    wait(true); fail(''); select(undefined)
    try {
      const target = await hubTargetResolve(session,{spaceId,projectId,folderId:path.folderId,kind:'file',expectedRevision:revision,
        selector:row.stableId?{by:'record',stableId:row.stableId}:{by:'entry',relPath:row.relPath}})
      if (ticket.current!==current) return
      if (JSON.stringify(target.relPath)!==JSON.stringify(row.relPath)) throw Error()
      if (duplicate(target)) fail(t('该附件已关联。','Already attached.'))
      else select(target)
    } catch {
      if (ticket.current===current) {reset();fail(t('文件已变化或不可用，请重新选择。','File changed or unavailable. Select it again.'))}
    } finally {if (ticket.current===current) wait(false)}
  }

  async function attach() {
    if (!projectId || !selected || locked || loading || checking || items.length>=32) return
    const { folderId,stableId,catalogRevision } = selected
    const current=++ticket.current
    wait(true)
    try {
      // 确认时只按先前选中的编号复核，绝不拿同名替代件的新目录修订补交。
      const proof=await hubTargetResolve(session,{spaceId,projectId,folderId,expectedRevision:revision,kind:'file',
        selector:{by:'record',stableId}})
      if (ticket.current!==current) return
      if (proof.catalogRevision!==catalogRevision || currentId(proof)!==currentId(selected) || duplicate(proof) ||
          JSON.stringify(proof.relPath)!==JSON.stringify(selected.relPath)) throw Error()
    } catch {
      if (ticket.current===current) {reset();fail(t('文件已变化或不可用，请重新选择。','File changed or unavailable. Select it again.'))}
      return
    }
    const ok=await save({attachments:[...items,{kind:'file',spaceId,projectId,folderId,stableId,catalogRevision}]})
    if (current!==ticket.current) return
    reset()
    if (ok) add(false)
    else fail(t('未关联，请重新核实文件。','Not attached. Verify the file again.'))
  }

  function page(delta:number) {
    if (path && listing?.page) void browse({...path,snapshotId:listing.page.snapshotId,offset:(path.offset ?? 0)+delta})
  }
  return <section>
    <h2>{t('附件','Attachments')} · {items.length}/32</h2>
    {items.map(file=>{
      const target=files.get(file.stableId)
      const name=target && caption(target)
      return <div className="hub-todo-line" key={file.stableId}>
        {name && target ? <button className="hub-btn" aria-label={t('定位附件 ','Locate attachment ')+name}
          onClick={()=>locate(target)}>{name}</button> :
          <span>{target===undefined ? t('正在核实…','Verifying…') : t('附件暂不可用','Attachment unavailable')}</span>}
        <button className="hub-btn" disabled={locked} onClick={()=>void save({attachments:items.filter(i=>i!==file)})}>
          {t('移除关联','Detach')}</button>
      </div>
    })}
    {!projectId ? t('选择并保存所属项目后可关联文件。','Save a project selection to attach files.') :
      !roots.length ? t('暂无可用的授权目录。','No authorized folders available.') :
      !adding ? <button className="hub-btn" disabled={locked || checking || items.length>=32} onClick={()=>add(true)}>{t('添加附件','Add attachment')}</button> :
      <>
        <div className="hub-todo-line">
          <label>{t('附件目录','Attachment folder')}
            <select className="hub-select" value={path?.folderId ?? ''} disabled={locked}
              onChange={e=>void browse({folderId:e.target.value,relPath:[]})}>
              <option value="">{t('选择目录','Select folder')}</option>
              {roots.map(f=><option key={f.id} value={f.id}>{caption({projectId,folderId:f.id,relPath:[]})}</option>)}
            </select>
          </label>
          <button className="hub-btn" onClick={()=>{reset();add(false)}}>{t('取消','Cancel')}</button>
        </div>
        {path && path.relPath.length>0 && <div className="hub-todo-line">
          <button className="hub-btn" disabled={locked} onClick={()=>void browse({folderId:path.folderId,relPath:path.relPath.slice(0,-1)})}>
            {t('上一级','Up')}</button>{path.relPath.join('/')}</div>}
        {error && <div role="alert">{error}</div>}
        {loading && <span role="status">{t('正在核实…','Verifying…')}</span>}
        {listing && <>
          <div className="hub-attachment-list">
            {listing.entries.map(row=><button key={row.name} disabled={locked || loading} className="hub-btn"
              aria-pressed={row.kind==='file' ? selected?.relPath.at(-1)===row.name : undefined} onClick={()=>void choose(row)}>
              {row.kind==='folder'?<Folder size={15}/>:<File size={15}/>}<span>{row.name}</span></button>)}
            {listing.page?.complete===false ? t('部分内容未能读取。','Some items could not be read.') :
              !listing.entries.length && t('目录为空','Empty folder')}
          </div>
          <div className="hub-todo-line">
            {!!listing.page?.offset && <button className="hub-btn" disabled={locked} onClick={()=>page(-folderPageSize)}>{t('上一页','Previous')}</button>}
            {listing.truncated && (listing.page ? <button className="hub-btn" disabled={locked} onClick={()=>page(folderPageSize)}>
              {t('下一页','Next')}</button> : t('仅显示前 200 项','Showing the first 200 items'))}
          </div>
        </>}
        {selected && <div className="hub-todo-line">{caption(selected)}
          <button className="hub-btn hub-btn--primary" disabled={locked || loading} onClick={()=>void attach()}>{t('确认关联','Confirm attachment')}</button>
        </div>}
      </>}
  </section>
}
