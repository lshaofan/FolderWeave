import { Command, Workflow } from 'lucide-react'
import { useGraphSearch, type GraphHit } from './bridge/graphSearch'
import { useCallback, useEffect, useRef, useState } from 'react'
import { ArrowLeft, ArrowUpRight, File, FolderClosed, ListFilter, Pause, Play, RefreshCw, Search, SlidersHorizontal, X } from 'lucide-react'
import { navigateFolder, type FolderPage } from './bridge/folder'
import { restoreFolder } from './bridge/layout'
import { errorCode } from './bridge/errors'
import { cancelSearch, controlSearch, readSearch, textTypes, type Edit, type Hit, type SearchView, type TextType } from './bridge/search'
import { entryKey, graphKey, Favorite, type Bookmarks } from './navigation/bookmarks'
import { SmartFolders } from './SmartFolders'
import { Highlight, SearchFilters } from './SearchFilters'
import { formatSize } from './Folder'
import './styles/search.css'

const copy = {
  zh: {
    expiredFolder:'目录已变化，请刷新后重新选择结果。', refreshFolder:'刷新目录',
    workspacePaused:'工作空间索引已暂停', pauseAll:'暂停整个工作空间', resumeAll:'恢复工作空间索引',
    warning:'暂停空间索引会清除所有窗口的索引和正文授权。',
    filter:'筛选',regex:'正则表达式无效，请修改后重试',invalid:'查询条件无效，请检查格式或缩短表达式',
    title:'搜索文件',back:'返回', placeholder:'搜索名称、路径、标签或已授权的正文',settings:'索引设置', results:'搜索结果',
    empty:'没有匹配的文件',none:'请先打开文件夹',hint:'在本窗口已打开的文件夹中搜索', limited:'原件正文未开启',
    paused:'索引已暂停', cleared:'索引已清除',pause:'暂停',resume:'继续',clear:'清除索引',rebuild:'重建索引',
    scope:'本次打开的正文授权',root:'整个文件夹',current:'当前目录',fileTypes:'文本类型',apply:'应用授权',off:'关闭正文',enabled:'已授权',
    clearPrompt:'清除本窗口的索引？重建前搜索不可用。原件和管理数据会保留。', confirm:'确认清除',cancel:'取消',
    fail:'无法读取当前索引。请检查目录访问权限后重试。',changed:'目录或授权已变化，请重新核对。',retry:'重新读取',
    name:'名称',path:'路径',basic:'属性',tag:'标签',body:'正文',note:'备注', folder:'文件夹', index:'已索引', waiting:'正在检索…',
    find:'定位',choose:'授权目录', progress:'正在更新索引…', stop:'停止搜索',stopped:'搜索已停止', truncated:'仅显示前 100 项',
  },
  en: {
    expiredFolder:'Refresh the folder and select a result again.', refreshFolder:'Refresh folder',
    workspacePaused:'Workspace indexing paused', pauseAll:'Pause workspace indexing', resumeAll:'Resume workspace indexing',
    warning:'Pausing the workspace clears indexes and content access in every window.',
    filter:'Filters',regex:'Invalid regular expression. Edit the pattern to try again.',invalid:'Check filter formats or shorten the expression.',
    title:'Search files',back:'Back',placeholder:'Search names, paths, tags or authorized text',settings:'Index settings',results:'Search results',
    empty:'No matching files',none:'Open a folder first',hint:'Search folders open in this window',limited:'File content is off',
    paused:'Index paused',cleared:'Index cleared',pause:'Pause',resume:'Resume',clear:'Clear index',rebuild:'Rebuild index',
    scope:'File content for this session',root:'Entire folder',current:'Current directory',fileTypes:'Text formats',apply:'Apply access',off:'Turn off content',enabled:'Allowed',
    clearPrompt:'Clear this window’s index? Search will be unavailable until rebuilt. Files and project data will stay intact.',confirm:'Clear',cancel:'Cancel',
    fail:'Cannot read the index. Check folder access and retry.',changed:'Folder or access changed. Review the current selection.',retry:'Retry',
    name:'Name',path:'Path',basic:'Property',tag:'Tag',body:'Content',note:'Note',folder:'Folder',index:'Indexed',waiting:'Searching…',
    find:'Locate',choose:'Folder access',progress:'Updating index…',stop:'Stop search',stopped:'Search stopped',truncated:'Showing the first 100 results',
  },
}
type Words = typeof copy.zh
type Props = {
  onJump?:(hit:GraphHit)=>Promise<boolean>
  onCommands?:(query:string)=>void
  bookmarks?: Bookmarks
  initial?: { query:string; smartId:string }
  onRefresh?:(page:FolderPage, previousCursor:string)=>void
  smart?:boolean, onDirty?:(dirty:boolean)=>void
  session:string, pages:FolderPage[], active:FolderPage|null, language:keyof typeof copy
  onClose:()=>void, onExpired:()=>void, onLocate:(page:FolderPage)=>void
}

export function SearchPage({onJump,onCommands,bookmarks,initial,smart,onRefresh,onDirty,session,pages,active,language,onClose,onExpired,onLocate}:Props) {
  const t=copy[language]
  const [query,setQuery]=useState(initial?.query??'')
  const [editing,setEditing]=useState(false)
  const [filters,setFilters]=useState(false)
  const [settings,setSettings]=useState(false)
  const [view,setView]=useState<SearchView>()
  const [expiredFolder,setExpiredFolder]=useState<FolderPage>()
  const [problem,setProblem]=useState<'expiredFolder'|'fail'|'changed'|'stopped'|'invalid'|'regex'>()
  const [refresh,setRefresh]=useState(0)
  const [busy,setBusy]=useState(false)
  const [choice,choose]=useState(0)
  const field=useRef<HTMLInputElement>(null)
  const results=useRef<HTMLDivElement>(null)
  const inFlight=useRef<string | null>(null)
  const locked=useRef(false)
  const stopped=useRef(false)
  const invalidate=useCallback(()=>{
    const id=inFlight.current
    inFlight.current=null
    if(id) void cancelSearch(session,id).catch(()=>{})
  },[session])
  const reload=useCallback(()=>{
    stopped.current=false
    invalidate()
    setView(undefined)
    setProblem(undefined)
    setExpiredFolder(undefined)
    choose(0)
    setRefresh(v=>v+1)
  },[invalidate])

  useEffect(()=>{
    function onChange(e:Event) {
      if(e.type==='folderweave-change'&&(e as CustomEvent).detail?.kind==='layout')return
      if(!locked.current&&!stopped.current)reload()
    }
    const events=['folderweave-change','folderweave-search','focus']
    for(const event of events)window.addEventListener(event,onChange)
    return ()=>{for(const event of events)window.removeEventListener(event,onChange)}
  },[reload])
  useEffect(()=>{
    if(!pages.length&&!settings)return
    let live=true
    const id=crypto.randomUUID()
    const timer=window.setTimeout(()=>{
      if(!live||locked.current||stopped.current)return
      inFlight.current=id
      void readSearch(session,id,query,settings).then(data=>{
        if(live&&inFlight.current===id)setView(data)
      }).catch(error=>{
        if(!live||inFlight.current!==id)return
        if(errorCode(error)==='STALE_SESSION')onExpired()
        else if(errorCode(error)==='INVALID_REGEX')setProblem('regex')
        else if(errorCode(error)==='INVALID_QUERY')setProblem('invalid')
        else setProblem(errorCode(error)==='CANCELLED'?'stopped':'fail')
      }).finally(()=>{if(inFlight.current===id)inFlight.current=null})
    },!settings&&query?120:0)
    return ()=>{live=false;window.clearTimeout(timer);if(inFlight.current===id)invalidate()}
  },[session,query,settings,refresh,pages,invalidate,onExpired])

  async function execute(operation:()=>Promise<void>, destination?:FolderPage) {
    if(locked.current)return
    locked.current=true;setBusy(true);invalidate();setView(undefined);setProblem(undefined)
    try {await operation();reload()}
    catch(error) {
      if(errorCode(error)==='STALE_SESSION')onExpired()
      else if(destination && onRefresh && errorCode(error)==='STALE_REVISION') {
        setExpiredFolder(destination)
        setProblem('expiredFolder')
      }
      else setProblem(['STALE_REVISION','STALE_PAGE','STORAGE_CHANGED'].includes(String(errorCode(error)))?'changed':'fail')
    } finally {locked.current=false;setBusy(false)}
  }
  function locate(hit:Hit) {
    const page=pages.find(p=>p.tabId===hit.tabId)
    if(!page||!view)return
    void execute(async()=>{
      const destination=hit.kind==='file'?hit.path.slice(0,-1):hit.path
      const locatedName=hit.kind==='file'?hit.path.at(-1):undefined
      const result=await restoreFolder(session,page.cursor,destination,locatedName)
      bookmarks?.record(entryKey(page,hit.recordId))
      onLocate({...result,locatedName})
    },page)
  }
  function refreshResultFolder() {
    if (!expiredFolder || !onRefresh) return
    void execute(async () => {
      const next = await navigateFolder(session,expiredFolder.cursor,'refresh')
      onRefresh(next,expiredFolder.cursor)
    })
  }
  function update(value:string) {setQuery(value);reload()}
  function toggleSettings() {
    setSettings(!settings)
    reload()
    if(settings)requestAnimationFrame(()=>field.current?.focus())
  }
  function stop() { stopped.current=true;invalidate();setProblem('stopped') }
  const blocked=busy||editing
  const allowGraph=onJump&&pages.length&&!settings&&!editing&&(!problem||problem==='fail')
  const graph=useGraphSearch(session,allowGraph&&query.trim()?query.trim():undefined,onExpired)
  const graphNames=language==='zh'?{canvas:'画布',topic:'主题',node:'节点',edge:'关系'}:
    {canvas:'Canvas',topic:'Topic',node:'Node',edge:'Relation'}
  const fileHits=view&&!view.paused&&!view.cleared&&!view.workspacePaused&&!problem&&query.trim()?view.hits:[]
  const count=fileHits.length+graph.hits.length
  const selected=choice<count?choice:0
  async function jump(hit:GraphHit){
    if(!onJump||locked.current||blocked)return
    locked.current=true
    setBusy(true)
    try {
      if(!await onJump(hit)){graph.retry();setProblem('changed')}
    } finally {locked.current=false;setBusy(false)}
  }
  const message= !pages.length&&!settings?t.none:busy?t.progress:problem?t[problem]:!view?t.waiting:
    view.workspacePaused?t.workspacePaused:view.cleared?t.cleared:view.paused?t.paused:!query.trim()?t.hint:!view.total&&!graph.hits.length?(graph.loading?t.waiting:t.empty):null
  return <section className="file-search" aria-label={t.title} onKeyDown={event=>{
    if(event.nativeEvent.isComposing)return
    if(event.key==='Escape'&&!blocked){event.preventDefault();if(settings)toggleSettings();else onClose()}
  }}>
    <div className="search-tools">
      <button disabled={blocked} onClick={onClose}><ArrowLeft/>{t.back}</button>
      <div className="search-entry">
        <Search size={18}/>
        <input type="search" autoFocus ref={field} aria-label={t.title} placeholder={onJump?(language==='zh'?'搜索文件、画布、主题或关系':'Search files, canvases, topics or relations'):t.placeholder}
          disabled={blocked||settings} maxLength={1024} value={query} onChange={e=>update(e.target.value)}
          onKeyDown={e=>{
            if(e.nativeEvent.isComposing||!count||settings||blocked)return
            if(e.key==='Enter'){
              e.preventDefault()
              const file=fileHits[selected]
              if(file)void locate(file)
              else void jump(graph.hits[selected-fileHits.length]!)
            }
            if(e.key==='ArrowDown'||e.key==='ArrowUp'){
              e.preventDefault()
              const i=(selected+(e.key==='ArrowDown'?1:-1)+count)%count
              choose(i);results.current?.children[i]?.scrollIntoView?.({block:'nearest'})
            }
          }}/>
        {query&&<button disabled={blocked} aria-label={t.cancel} onClick={()=>{update('');field.current?.focus()}}><X/></button>}
      </div>
      {!settings&&onCommands&&<button disabled={blocked} onClick={()=>onCommands(query)}
        aria-label={language==='zh'?'搜索命令与设置':'Search commands and settings'} title={language==='zh'?'搜索命令与设置':'Search commands and settings'}><Command/></button>}
      {!settings&&<button disabled={blocked} aria-pressed={filters} onClick={()=>setFilters(!filters)}><ListFilter/>{t.filter}</button>}
      <button disabled={blocked} aria-pressed={settings} onClick={toggleSettings}><SlidersHorizontal/>{settings?t.results:t.settings}</button>
    </div>
    {smart&&<div hidden={settings}>
      <SmartFolders initialId={initial?.smartId} session={session} language={language} query={query} onSelect={update}
        onExpired={onExpired} disabled={busy} onEditing={value=>{setEditing(value);onDirty?.(value)}}/>
    </div>}
    {filters&&!settings&&!editing&&<SearchFilters query={query} language={language} update={update}/>}
    {view&&<div className="search-info">
      {view.workspacePaused?<span>{t.workspacePaused}</span>:(view.paused||view.cleared||!settings)&&<span>{view.paused?t.paused:view.cleared?t.cleared:t.index+' '+view.indexed+' · '+formatSize(view.bytes)}</span>}
      <span>{view.scopes.length?t.enabled+' '+view.scopes.length:t.limited}</span>
      {!settings&&query&&<span>{t.results} {view.total+graph.hits.length}{graph.truncated?'+':''} {view.total>view.hits.length?t.truncated:''}</span>}
    </div>}
    {graph.failed&&<div className="search-info" role="alert">{language==='zh'?'无法读取画布':'Could not read canvases'}<button onClick={graph.retry}>{t.retry}</button></div>}
    {message&&(!settings||!view)&&<div className={graph.hits.length?'search-info':'search-message'} role={problem?'alert':'status'}>
      {message}
      {problem==='expiredFolder' ? <button disabled={blocked} onClick={refreshResultFolder}><RefreshCw/>{t.refreshFolder}</button>
        : problem&&problem!=='invalid'&&problem!=='regex'&&<button onClick={reload}><RefreshCw/>{t.retry}</button>}
      {!busy&&!problem&&!!pages.length&&!view&&<button onClick={stop}>{t.stop}</button>}
    </div>}
    {settings&&view&&<IndexSettings key={view.revision} t={t} pages={pages} initial={active} view={view}
      apply={edit=>void execute(()=>controlSearch(session,view.revision,edit))}/>}
    {!settings&&count>0&&<div ref={results} className="search-results" aria-label={t.results}>
      {fileHits.map((item,index)=><div className="search-hit" key={item.tabId+':'+item.recordId}>
      <button data-current={index===selected} disabled={blocked}
        onFocus={()=>choose(index)} onClick={()=>locate(item)}>
        {item.kind==='file'?<File/>:<FolderClosed/>}
        <span><strong><bdi><Highlight value={item.path.at(-1)??item.root} ranges={item.source==='name'?item.ranges:undefined}/></bdi></strong>
          <small>{[item.root,...item.path.slice(0,-1)].join(' / ')}</small>
          {item.source!=='name'&&item.excerpt&&<span><Highlight value={item.excerpt} ranges={item.ranges}/></span>}
        </span>
        <small>{t[item.source]}</small><ArrowUpRight aria-label={t.find}/>
      </button>
      <Favorite bookmarks={bookmarks} id={entryKey(pages.find(p=>p.tabId===item.tabId),item.recordId)}
        name={item.path.at(-1)??item.root} language={language} disabled={blocked}/>
      </div>)}
      {graph.hits.map((hit,index)=><div className="search-hit" key={JSON.stringify([hit.tabId,hit.canvasId,hit.nodeId,hit.edgeId])}>
        <button data-current={selected===fileHits.length+index} disabled={blocked}
          onFocus={()=>choose(fileHits.length+index)} onClick={()=>jump(hit)}>
          <Workflow/><span><strong><bdi>{hit.label}</bdi></strong><small>{hit.detail}</small></span>
          <small>{graphNames[hit.kind]}</small><ArrowUpRight aria-label={t.find}/>
        </button>
        <Favorite bookmarks={bookmarks} id={graphKey(pages.find(p=>p.tabId===hit.tabId),hit)}
          name={hit.label} language={language} disabled={blocked}/>
      </div>)}
    </div>}
  </section>
}

function IndexSettings({view,t,pages,initial,apply}:{
  view:SearchView,t:Words,pages:FolderPage[],initial:FolderPage|null,apply:(edit:Edit)=>void
}) {
  const [tab,setTab]=useState(initial?.tabId??pages[0]?.tabId)
  const [clear,setClear]=useState(false)
  const page=pages.find(item=>item.tabId===tab)
  const granted=view.scopes.find(scope=>scope.tabId===tab)
  return <div className="search-settings">
    <div className="search-actions">
      <button onClick={()=>apply({action:'workspace',paused:!view.workspacePaused})}>
        {view.workspacePaused?t.resumeAll:t.pauseAll}
      </button>
      {!view.workspacePaused&&!!pages.length&&<>

      {!view.cleared&&<button onClick={()=>apply({action:view.paused?'resume':'pause'})}>
        {view.paused?<Play/>:<Pause/>}{view.paused?t.resume:t.pause}</button>}
      <button onClick={()=>apply({action:'rebuild'})}><RefreshCw/>{t.rebuild}</button>
      {!view.cleared&&<button onClick={()=>setClear(true)}>{t.clear}</button>}
      </>}
    </div>
    {!view.workspacePaused&&<small>{t.warning}</small>}
    {!view.workspacePaused&&!!pages.length&&<>
    {clear&&<div role="alert"><p>{t.clearPrompt}</p><div className="search-actions">
      <button onClick={()=>setClear(false)}>{t.cancel}</button>
      <button onClick={()=>apply({action:'clear'})}>{t.confirm}</button>
    </div></div>}
    <h2>{t.scope}</h2>
    <select aria-label={t.choose} value={tab} onChange={e=>setTab(e.target.value)}>
      {pages.map((p,i)=><option key={p.tabId} value={p.tabId}>{i+1}. {p.breadcrumbs[0]}</option>)}
    </select>
    {page&&<TextScope key={tab} page={page} t={t} granted={granted} apply={apply}/>}
    </>}
  </div>
}
function TextScope({page,granted,t,apply}:{page:FolderPage,granted:SearchView['scopes'][number]|undefined,t:Words,apply:(edit:Edit)=>void}) {
  const [types,setTypes]=useState<TextType[]>(granted?.types??[])
  const [scope,setScope]=useState<'root'|'current'>(page.breadcrumbs.length>1?'current':'root')
  function save(next:TextType[]) {apply({action:'text',cursor:page.cursor,scope,types:next})}
  return <>
    {granted&&<p>{t.enabled} · {[page.breadcrumbs[0],...granted.path].join(' / ')} · {granted.types.join(', ')}</p>}
    <select aria-label={t.scope} value={scope} onChange={e=>setScope(e.target.value as 'current'|'root')}>
      <option value="root">{t.root} · {page.breadcrumbs[0]}</option>
      {page.breadcrumbs.length>1&&<option value="current">{t.current} · {page.breadcrumbs.join(' / ')}</option>}
    </select>
    <fieldset><legend>{t.fileTypes}</legend>
      {textTypes.map(kind=><label key={kind}><input type="checkbox" checked={types.includes(kind)}
        onChange={()=>setTypes(prev=>prev.includes(kind)?prev.filter(v=>v!==kind):[...prev,kind])}/>.{kind}</label>)}
    </fieldset>
    <div className="search-actions">
      <button className="primary" disabled={!types.length} onClick={()=>save(types)}>{t.apply}</button>
      {granted&&<button onClick={()=>save([])}>{t.off}</button>}
    </div>
  </>
}
