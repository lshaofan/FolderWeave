import { lazy, Suspense, useEffect, useMemo, useRef, useState } from 'react'
import { ArrowLeft, ChevronLeft, ChevronRight, File, FolderClosed, FolderOpen, RefreshCw, Search } from 'lucide-react'
import { applyMetadata, readCatalog, readMetadata, watchCatalog, type Action, type Catalog, type Panel, type Scope } from './bridge/catalog'
import { errorCode } from './bridge/errors'
import { restoreFolder } from './bridge/layout'
import type { FolderPage } from './bridge/folder'
import { catalogCopy } from './catalogCopy'
import { MetadataEditor } from './MetadataEditor'
import './styles/catalog.css'

const VersionsPage=lazy(async()=>({default:(await import('./VersionsPage')).VersionsPage}))
const RenamePage=lazy(async()=>({default:(await import('./RenamePage')).RenamePage}))
const FileReviewPage = lazy(async () => ({ default: (await import('./FileReviewPage')).FileReviewPage }))

type Props = {
  fileReview?: boolean
  versions?: boolean, rename?: boolean, manage?: boolean
  initialTemplate?: {scope:Scope;templateId:string}
  session: string, cursor: string, language: keyof typeof catalogCopy
  onClose: () => void, onExpired: () => void, onBusy: (value:boolean) => void, onDirty: (value:boolean) => void
  layoutKey?:string, tabId?:string, onRefresh?:()=>void
  onLocate?: (page:FolderPage) => void
}
const limit = 100
const markChanged = (issue?: string) => issue==='reconnectConflict' ? issue : 'changed'
export function CatalogPage({fileReview,versions,rename,manage,initialTemplate,session,cursor,language,onClose,onExpired,onBusy,onDirty,onLocate,tabId,layoutKey,onRefresh}:Props) {
  const t = catalogCopy[language]
  const [catalog,setCatalog] = useState<Catalog>()
  const [panel,setPanel] = useState<Panel>()
  const [scope,setScope] = useState<Scope>(initialTemplate?.scope??'project')
  const [selected,setSelected] = useState<string[]>([])
  const [query,setQuery] = useState('')
  const [filter,setFilter] = useState('')
  const [offset,setOffset] = useState(0)
  const [reading,setReading] = useState(true)
  const [offline,setOffline] = useState<'paused'|'limit'|'changed'>()
  const [showPanel,setShowPanel] = useState(!!initialTemplate)
  const [tool,setTool]=useState<'versions'|'rename'>()
  const versionsButton=useRef<HTMLButtonElement>(null)
  const renameButton=useRef<HTMLButtonElement>(null)
  const [reviewOpen,setReviewOpen] = useState(false)
  const reviewButton = useRef<HTMLButtonElement>(null)
  const invalidated = useRef(false)
  const pinned = useRef<string | undefined>(undefined)
  const [saving,setSaving] = useState(false)
  const [revision,setRevision] = useState(0)
  const [issue,setIssue] = useState<'changed'|'invalid'|'error'|'pending'|'reconnectConflict'>()
  const [saved,setSaved] = useState(false)
  const [dirty,setDirty] = useState(false)
  const [confirmation,setConfirmation] = useState<Action>()
  const pending = useRef(false)
  const writeEpoch = useRef(0)
  const rescan = useRef<(force:boolean)=>void>(()=>{})
  const data = panel?.data
  const conflicted = issue==='reconnectConflict'
  function draft(value:boolean) {
    pinned.current=value ? pinned.current??catalog?.revision : undefined
    setDirty(value); onDirty(value)
  }
  function confirm(action?:Action) {
    pinned.current=action ? pinned.current??catalog?.revision : dirty?pinned.current:undefined
    setConfirmation(action)
  }

  useEffect(()=>{
    if(tool)return
    invalidated.current=false
    let live=true
    let running=false
    let queued:boolean|undefined
    let known:string|undefined
    async function load(force:boolean) {
      if (!live||invalidated.current) return
      if (running || pending.current) { queued=force || (queued??false); return }
      // 保存会在宿主内另起扫描。旧扫描即使晚到或收到取消，也不能覆盖保存后的选择。
      const epoch=writeEpoch.current
      running=true
      if(force) setReading(true)
      try {
        const view=await readCatalog(session,cursor,force?undefined:known)
        if(!live || invalidated.current || epoch!==writeEpoch.current || !view) return
        known=view.revision
        setOffline(undefined)
        if(pinned.current && pinned.current!==view.revision){
          setIssue(markChanged)
          setConfirmation(undefined)
          setSaved(false)
        }
        setCatalog(view)
        const valid=new Set(view.records.filter(r=>r.state==='present').map(r=>r.id))
        if(!pinned.current) setSelected(ids=>ids.filter(id=>valid.has(id)))
      } catch(reason) {
        if(!live || invalidated.current || epoch!==writeEpoch.current) return
        if(errorCode(reason)==='STALE_SESSION') onExpired()
        else {
          known=undefined
          setCatalog(undefined);setConfirmation(undefined);setSaved(false)
          if(!pinned.current)setSelected([])
          const code=errorCode(reason)
          setOffline(code==='CATALOG_LIMIT'?'limit':code==='STALE_REVISION'||code==='STALE_PAGE'?'changed':'paused')
        }
      } finally {
        running=false
        if(live) setReading(false)
        if(queued!==undefined){ const force=queued; queued=undefined; void load(force) }
      }
    }
    rescan.current=force=>{ void load(force) }
    function remote(event:Event) {
      const change=(event as CustomEvent).detail
      if(!change || (tabId&&change.tabId===tabId) || (change.layoutKey&&change.layoutKey!==layoutKey))return
      if(!['rules','project','metadata','sharing'].includes(change.kind))return
      setSaved(false);setConfirmation(undefined)
      if(change.kind==='rules'||change.kind==='project'){
        invalidated.current=true
        setCatalog(undefined);setOffline('changed');setReading(false)
        setSelected([])
      } else if(pinned.current) setIssue(markChanged)
      else setRevision(value=>value+1)
    }
    window.addEventListener('folderweave-change',remote)
    const stop=watchCatalog(session,cursor,()=>{ void load(false) })
    void load(true)
    return ()=>{live=false; stop();window.removeEventListener('folderweave-change',remote)}
  },[session,cursor,onExpired,layoutKey,tabId,tool])

  useEffect(()=>{
    let live=true
    setPanel(undefined)
    void readMetadata(session,cursor,scope).then(value=>{if(live) setPanel(value)}).catch(reason=>{
      if(!live) return
      const code=errorCode(reason)
      if(code==='STALE_SESSION') onExpired()
      else if(code==='RECONNECT_CONFLICT') setIssue('reconnectConflict')
      else setIssue(markChanged)
    })
    return ()=>{live=false}
  },[session,cursor,scope,revision,onExpired])

  const assignments=useMemo(()=>new Map(data?.assignments.map(x=>[x.recordId,x])),[data])
  const visible=useMemo(()=>{
    const term=query.trim().toLowerCase()
    const matches=new Set(data?.tags.filter(tag=>tag.name.toLowerCase().includes(term)).map(tag=>tag.id))
    return (catalog?.records??[]).filter(record=>{
      const tags=assignments.get(record.id)?.tagIds??[]
      return (!filter||tags.includes(filter)) && (!term||record.path.join('/').toLowerCase().includes(term)||tags.some(id=>matches.has(id)))
    })
  },[data,catalog,query,filter,assignments])
  const start=Math.min(offset,Math.max(0,Math.floor((visible.length-1)/limit)*limit))
  const rows=visible.slice(start,start+limit)
  const blocked=saving||reading||!!offline||!!confirmation
  const merging=confirmation?.op==='mergeTag'?data?.tags.find(tag=>tag.id===confirmation.id):undefined
  const batch=confirmation && 'recordIds' in confirmation ? confirmation : undefined
  const restoring=confirmation?.op==='undoBatch'?data?.undoBatchPreview:undefined
  const undoing=confirmation?.op==='undoMerge'?data?.undoMergePreview:undefined
  const affected=new Set(batch?.recordIds??restoring?.recordIds)
  const changes=confirmation?catalog?.records.filter(row=>affected.has(row.id))??[]:[]
  const unavailable=!!restoring&&(affected.size!==changes.length||changes.some(row=>row.state!=='present'))
  const target=confirmation?.op==='mergeTag'?data?.tags.find(tag=>tag.id===confirmation.into):undefined
  const present=rows.filter(row=>row.state==='present').map(row=>row.id)
  const all=present.length>0 && present.every(id=>selected.includes(id))
  function toggle(ids:string[],remove:boolean) {
    setSelected(prev=>remove?prev.filter(id=>!ids.includes(id)):[...new Set([...prev,...ids])].slice(0,256))
    setSaved(false)
  }
  function reload() {
    setIssue(undefined);setConfirmation(undefined);setSaved(false);setFilter('');draft(false)
    setRevision(v=>v+1);rescan.current(true)
  }
  function changeScope(next:Scope) {
    setScope(next);setPanel(undefined);setSaved(false);setFilter('');setIssue(undefined)
  }
  async function commit(action:Action,confirmed=false) {
    if(!catalog || pending.current || offline || invalidated.current || issue==='changed' || conflicted || !data?.canSave) return
    if(pinned.current && pinned.current!==catalog.revision){setIssue('changed');return}
    if(!confirmed && (action.op==='mergeTag'||action.op==='undoMerge'||action.op==='undoBatch')) {confirm(action); return}
    writeEpoch.current++
    pending.current=true; onBusy(true);setSaving(true);setSaved(false);setIssue(undefined)
    try {
      const next=await applyMetadata(session,cursor,catalog.revision,data,action,confirmed)
      if(!invalidated.current){setPanel(next);setConfirmation(undefined);setSaved(true);draft(false)}
      if(action.op==='mergeTag'||action.op==='undoMerge') setFilter('')
    } catch(reason) {
      const code=errorCode(reason)
      if(code==='STALE_SESSION') onExpired()
      else if(code==='CONFIRM_METADATA') confirm(action)
      else {
        confirm()
        setIssue(code==='RECONNECT_CONFLICT'?'reconnectConflict':code==='KNOWLEDGE_PENDING'?'pending':code==='INVALID_METADATA'?'invalid':
          code==='STALE_REVISION'||code==='STORAGE_CHANGED'||code==='STALE_PAGE'?'changed':'error')
      }
    } finally {
      pending.current=false;setSaving(false);onBusy(false);rescan.current(false)
    }
  }
  async function locate(location:string[]) {
    if(!onLocate || pending.current) return
    pending.current=true;setSaving(true);onBusy(true)
    try { onLocate(await restoreFolder(session,cursor,location)) }
    catch(reason) { if(errorCode(reason)==='STALE_SESSION') onExpired(); else setIssue('changed') }
    finally {pending.current=false;setSaving(false);onBusy(false)}
  }
  function refreshReconnectedCatalog() {
    writeEpoch.current++
    setCatalog(undefined)
    setPanel(undefined)
    setSelected([])
    setReading(true)
    setRevision(value => value + 1)
    if (!tool) rescan.current(true)
  }
  if (tool) {
    const closeTool = () => {
      onDirty(false)
      setTool(undefined)
      requestAnimationFrame(() => (tool==='versions'?versionsButton:renameButton).current?.focus())
    }
    const props={session,cursor,layoutKey,tabId,language,onBusy,onExpired,onDirty,onChanged:refreshReconnectedCatalog,onClose:closeTool}
    return <Suspense fallback={<p className="catalog-message" role="status">{t.loading}</p>}>
      {tool==='versions'?<VersionsPage {...props}/>:<RenamePage {...props} manage={!!manage}/>}
    </Suspense>
  }
  if (fileReview && reviewOpen) return <Suspense fallback={<p className="catalog-message" role="status">{t.loading}</p>}>
    <FileReviewPage session={session} cursor={cursor} layoutKey={layoutKey} tabId={tabId}
      language={language} onBusy={onBusy} onExpired={onExpired}
      onChanged={refreshReconnectedCatalog}
      onBack={() => { setReviewOpen(false); requestAnimationFrame(() => reviewButton.current?.focus()) }}/>
  </Suspense>

  return <section className="catalog-view" aria-label={t.title}>
    <div className="catalog-head">
      <button autoFocus disabled={saving} onClick={onClose}><ArrowLeft/>{dirty?t.discard:t.back}</button>
      <h1>{t.title}</h1>
      {catalog && <small>{t.change} {catalog.revision}</small>}
      {fileReview && data?.projectId && <button type="button" ref={reviewButton} disabled={saving || dirty || !!confirmation}
        onClick={() => setReviewOpen(true)}>{t.fileReview}</button>}
      {versions && data?.projectId && <button ref={versionsButton} disabled={saving||dirty||!!confirmation} onClick={()=>setTool('versions')}>{language==='zh'?'版本组':'Versions'}</button>}
      {rename && data?.projectId && <button ref={renameButton} disabled={saving||dirty||!!confirmation} onClick={()=>setTool('rename')}>{language==='zh'?'文件改名':'Rename files'}</button>}
      <button className="catalog-toggle" aria-pressed={showPanel} onClick={()=>setShowPanel(v=>!v)}>
        {showPanel?t.showList:t.openEditor} · {selected.length}
      </button>
      <button disabled={saving||reading||invalidated.current} onClick={()=>rescan.current(true)}><RefreshCw/>{t.refresh}</button>
    </div>
    {(issue||offline) && <div role="alert" className="catalog-message">{conflicted?t.reconnectConflict:offline?t[offline]:issue&&t[issue]}
      {conflicted ? scope==='space'&&<button type="button" disabled={saving} onClick={()=>{draft(false);changeScope('project')}}>
        {dirty?t.discardToProject:t.toProject}
      </button> : <>
        {offline==='changed'&&onRefresh&&<button disabled={saving} onClick={onRefresh}>{dirty?t.clearDraft:t.reload}</button>}
        {!offline&&<button onClick={reload} disabled={saving}>{dirty?t.clearDraft:t.reload}</button>}
      </>}</div>}
    <div className="catalog-split" data-editor={showPanel}>
      <div className="catalog-list">
        <div className="catalog-filters">
          <label><Search size={16}/><input type="search" aria-label={t.filter} placeholder={t.filter} value={query}
            onChange={e=>{setQuery(e.target.value);setOffset(0)}}/></label>
          <select aria-label={t.all} value={filter} onChange={e=>{setFilter(e.target.value);setOffset(0)}}>
            <option value="">{t.all}</option>
            {data?.tags.map(tag=><option key={tag.id} value={tag.id}>{tag.name} ({tag.count})</option>)}
          </select>
        </div>
        <div className="catalog-select">
          <input type="checkbox" checked={all} disabled={blocked||dirty||!present.length} aria-label={t.select} onChange={()=>toggle(present,all)}/>
          <span>{t.selected} {selected.length} / {visible.length}</span>
          {!!selected.length && <button disabled={dirty||blocked} onClick={()=>toggle(selected,true)}>{t.clear}</button>}
        </div>
        {selected.length===256 && <small role="status">{t.max}</small>}
        <div className="catalog-rows" aria-label={t.catalog} key={start}>
          {reading && <p role="status">{t.scanning}</p>}
          {!reading&&!offline&&!rows.length && <p role="status">{t.empty}</p>}
          {rows.map(row=>{
            const path=row.path.join(' / ')
            const chosen=selected.includes(row.id)
            const available=row.state==='present'
            const tags=assignments.get(row.id)?.tagIds??[]
            return <div className="catalog-row" key={row.id} data-selected={chosen}>
              <label><input type="checkbox" aria-label={path} checked={chosen}
                disabled={blocked||dirty||!available||(!chosen&&selected.length>=256)}
                onChange={()=>toggle([row.id],chosen)}/>
                {row.kind==='folder'?<FolderClosed/>:<File/>}
                <span><bdi title={path}>{path}</bdi>
                  {!!tags.length && <small>{data?.tags.filter(tag=>tags.includes(tag.id)).map(tag=>tag.name).join(' · ')}</small>}
                </span>
              </label>
              {!available?<small>{t[row.state]}</small>:onLocate&&<button title={t.locate} aria-label={t.locate+' '+path}
                disabled={blocked||dirty} onClick={()=>locate(row.kind==='folder'?row.path:row.path.slice(0,-1))}><FolderOpen/></button>}
            </div>
          })}
        </div>
        {visible.length>limit && <div className="catalog-pager">
          <button aria-label={t.previous} disabled={!start} onClick={()=>setOffset(start-limit)}><ChevronLeft/></button>
          {1+start/limit} / {Math.ceil(visible.length/limit)}
          <button aria-label={t.next} disabled={start+limit>=visible.length} onClick={()=>setOffset(start+limit)}><ChevronRight/></button>
        </div>}
      </div>
      <section className="catalog-panel" aria-label={t.work}>
        <div className="catalog-line">
          <select aria-label={t.scope} disabled={dirty||saving||!!confirmation} value={scope} onChange={e=>changeScope(e.target.value as Scope)}>
            <option value="project">{t.project}</option><option value="space">{t.space}</option>
          </select>
          {saved && <span role="status">{t.updated}</span>}
          {data&&!data.canSave && <span>{t.readonly}</span>}
        </div>
        {!panel&&!issue && <p role="status">{t.loading}</p>}
        {panel&&!data && <p>{t.noProject}</p>}
        {data?.canUndoBatch && !dirty && !confirmation &&
          <button disabled={blocked||conflicted||!data.canSave} onClick={()=>commit({op:'undoBatch'})}>{t.undoBatch}</button>}
        {confirmation && <div role="alert" className="catalog-confirm" ref={el=>el?.scrollIntoView?.({block:'nearest'})}>
          {undoing&&<><strong>{undoing.source} ← {data?.tags.find(tag=>tag.id===undoing.into)?.name}</strong>
            <p>{scope==='space'?t.space:t.project} · {t.impact(undoing.affectedProjects,undoing.affectedRecords)}</p></>}
          {(batch||restoring)&&<strong>{t.preview} · {affected.size}</strong>}
          {restoring&&<p>{scope==='space'?t.space:t.project} · {[
            ...data?.tags.filter(tag=>restoring.tagIds.includes(tag.id)).map(tag=>tag.name)??[],
            ...data?.fields.filter(field=>restoring.fieldIds.includes(field.id)).map(field=>field.name)??[],
          ].join(' · ')}</p>}
          {unavailable&&<p>{t.changed}</p>}
          {batch&&
            <p>{scope==='space'?t.space:t.project} · {batch.op==='tag'
              ?(batch.remove?t.remove:t.add)+' '+data?.tags.filter(tag=>batch.tagIds.includes(tag.id)).map(tag=>tag.name).join(' · ')
              :data?.fields.filter(field=>field.id in batch.values).map(field=>field.name).join(' · ')}</p>}
          {!!changes.length&&<ul>{changes.map(row=><li key={row.id}>{row.path.join(' / ')}</li>)}</ul>}
          {merging&&target?<><strong>{merging.name} → {target.name}</strong>
            <p>{scope==='space'?t.space:t.project} · {t.impact(merging.affectedProjects,merging.affectedRecords)}</p>
            <p>{t.danger}</p></>:!batch&&<p>{confirmation.op==='undoMerge'?t.undoWarning:confirmation.op==='undoBatch'?t.restoreBatch:t.duplicate}</p>}
          <div className="catalog-line">
            <button disabled={saving} onClick={()=>confirm()}>{t.cancel}</button>
            <button className="primary" disabled={saving||!!offline||unavailable} onClick={()=>commit(confirmation,true)}>{t.confirm}</button>
          </div>
        </div>}
        {panel && data && <MetadataEditor initialTemplate={initialTemplate?.scope===scope?initialTemplate.templateId:undefined} key={scope+revision} t={t} data={data} projects={panel.projects}
          selected={selected} records={catalog?.records??[]} disabled={blocked||issue==='changed'||conflicted}
          draft={draft} dirty={dirty} commit={action=>void commit(action)}/>}
      </section>
    </div>
  </section>
}
