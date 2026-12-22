import type { DirectorySource } from './bridge/directoryLinks'
import type { InboxDestination } from './inbox/ReferenceTarget'
import { inspectorCopy } from './overview/inspector/copy'
import { DirectoryInspector } from './overview/DirectoryInspector'
import { useInspector } from './overview/useInspector'
import type { GraphHit } from './bridge/graphSearch'
import { lazy, Suspense, useEffect, useId, useMemo, useRef, useState } from 'react'
import { ArrowDownRight, ArrowLeft, CalendarDays, CircleAlert, Eye, EyeOff, FolderOpen, GitFork, Images, Info, ListTree, Plus, Settings2, Table2, X } from 'lucide-react'
import type { Location as GraphLocation, NodeKind } from './bridge/graph'
import { errorCode } from './bridge/errors'
import type { FolderPage } from './bridge/folder'
import { createCanvas, overviewModes, updateOverview, type OverviewAction, type OverviewMode } from './bridge/overview'
import { canWrite, sharing } from './bridge/sharing'
import { overviewCopy, type Language } from './overview/copy'
import { buildDirectory, rootId } from './overview/directory'
import { useDirectoryTags } from './overview/useDirectoryTags'
import { DirectoryMap } from './overview/DirectoryMap'
import { DirectoryList, DirectoryThumbnails, DirectoryTimeline, DirectoryTree } from './overview/DirectoryViews'
import { useDirectoryCatalog, useOverviewState } from './overview/source'
import './styles/overview.css'

const Graph = lazy(async () => ({ default:(await import('./Graph')).Graph }))

type Props = {
  directory?: {
    links:boolean
    initial?:DirectorySource
    returnFrom?:InboxDestination
    restoreInboxFocus?:()=>void
    onTree?:(source:DirectorySource)=>void
    onInbox?:(target:InboxDestination)=>void
    onCollect?:(source:DirectorySource)=>Promise<'added'|'duplicate'|'failed'>
    onLocate?:(source:DirectorySource)=>void
  }
  metadata?: boolean
  onPick?: () => Promise<FolderPage | undefined>
  graph?: { focus?:GraphHit; onOpenSmart?:(id:string)=>void; onJump?:(hit:GraphHit)=>void; pages: FolderPage[]; onLocate: (target: GraphLocation, kind: NodeKind) => void; navigationPending: boolean
    onLocationAdvanced: (target: GraphLocation, previousCursor: string) => void }
  session: string
  page: FolderPage
  language: Language
  onRefresh?: () => void
  onExpired: () => void
  onBrowse: (location: string[]) => void
  onDirty: (value: boolean) => void
  onBusy: (value: boolean) => void
}

const viewIcons = { mindMap: GitFork, tree: ListTree, thumbnails: Images, list: Table2, timeline: CalendarDays }
const overviewId = ':overview'

export function Overview({ directory, metadata, onPick, graph: drawing, session, page, language, onExpired, onBrowse, onDirty, onBusy, onRefresh }: Props) {
  const t = overviewCopy[language]
  const root = page.breadcrumbs[0] ?? t.root
  const { cursor } = page
  const source = useDirectoryCatalog(session, page, onExpired)
  const [graphDirty, setGraphDirty] = useState(false)
  const prefs = useOverviewState(session, page, onExpired, graphDirty)
  const state = prefs.state
  const [showHidden, setShowHidden] = useState(false)
  const graph = useMemo(() => buildDirectory(source.catalog?.records ?? [], language, showHidden), [source.catalog, language, showHidden])
  const [selected, setSelected] = useState(directory?.initial?.tabId===page.tabId?directory?.initial?.recordId??rootId:rootId)
  const [focus, setFocus] = useState(rootId)
  const [expanded, setExpanded] = useState(new Set<string>())
  const graphLocked = graphDirty || !!drawing?.navigationPending
  const [editing, setEditing] = useState(false)
  const [name, setName] = useState('')
  const [localMode, setLocalMode] = useState<OverviewMode>('mindMap')
  const [showPrefs, setShowPrefs] = useState(false)
  const [creating, setCreating] = useState(false)
  const callbacks = useRef({ onBusy, onDirty })
  callbacks.current = { onBusy, onDirty }
  const draft = useRef(false)
  const inCreate = useRef(false)
  const compose = useRef(false)
  const opener = useRef<HTMLButtonElement>(null)
  const picker = useRef<HTMLSelectElement>(null)
  const preferenceButton = useRef<HTMLButtonElement>(null)
  const formFocus = useRef<'open' | 'created' | null>(null)
  const titleId = useId()
  const prefsId = useId()
  const nameId = useId()
  const createHelpId = useId()
  const canCreate = !!state?.canCreate
  const createHelp = canCreate || prefs.pending ? undefined : state?.projectId ? t.denied : t.saveProject
  const activeCanvas = state?.canvases.find(canvas => canvas.id === state.canvasId)
  const mode = state?.remembered ?? state?.defaultView ?? localMode
  const groups = useDirectoryTags(session,cursor,metadata && mode==='mindMap' && !activeCanvas && !prefs.pending ? source.catalog : undefined,onExpired)
  const activeFolder = graph.byId.get(focus)?.kind === 'folder' ? focus : rootId
  const candidate = graph.byId.get(selected)
  const selectedEntry = candidate?.state === 'present' ? candidate : null
  const panel=useInspector(graph,selected,!!directory&&!activeCanvas&&!editing,!!source.catalog)
  function select(id:string) {
    setSelected(id)
    const width=panel.layout.current?.clientWidth
    if(mode==='mindMap'&&graph.byId.get(id)?.kind==='folder'&&
      ((width&&width<860)||window.matchMedia?.('(width < 1040px)').matches))return
    panel.show(id)
  }
  function togglePanel(id:string) {
    if(panel.entry?.id===id){panel.close();return}
    setSelected(id)
    panel.show(id)
  }
  const [reveal,setReveal]=useState<{id:string}>()
  const priorView=useRef<string|undefined>(undefined)
  const viewKey=activeCanvas?.id??mode
  useEffect(()=>{
    if(!source.catalog||prefs.pending||priorView.current===viewKey)return
    priorView.current=viewKey
    if(!activeCanvas&&selectedEntry){
      if(mode==='tree'||mode==='mindMap')revealEntry(selectedEntry.id)
      else if(mode==='thumbnails'||mode==='list'){
        if(selectedEntry.id!==focus&&selectedEntry.parent!==focus){
          setFocus(selectedEntry.parent)
        }
      }
    }
  },[viewKey,prefs.pending,source.catalog,mode,activeCanvas,selectedEntry,focus])
  function revealEntry(id:string){
    const path=new Set<string>()
    let node=graph.byId.get(id)
    while(node&&node.parent!==rootId){
      path.add(node.parent)
      node=graph.byId.get(node.parent)
    }
    setExpanded(previous=>new Set([...previous,...path]))
    if(focus!==id&&!path.has(focus))setFocus(rootId)
    setReveal({id})
  }
  function showTree(id:string) {
    function revealInTree() {
      setSelected(id)
      panel.close()
      revealEntry(id)
    }
    if (mode === 'tree') revealInTree()
    else adjust({ kind: 'select', view: 'tree' }, revealInTree)
  }
  const [receipt,setReceipt]=useState<{id:string;result:'added'|'duplicate'|'failed'}>()
  const receiptGeneration=useRef(0)
  useEffect(()=>{
    receiptGeneration.current++
    setReceipt(undefined)
  },[panel.entry?.id])
  async function collect(){
    const id=panel.entry?.id
    if(!id||!page.tabId||!directory?.onCollect||graphLocked)return
    setReceipt(undefined)
    const generation=++receiptGeneration.current
    const result=await directory.onCollect({tabId:page.tabId,recordId:id})
    if(generation===receiptGeneration.current)setReceipt({id,result})
  }
  function locateEntry(){
    const entry=panel.entry??selectedEntry
    if(!entry)return
    if(directory?.onLocate&&page.tabId)directory.onLocate({tabId:page.tabId,recordId:entry.id})
    else browse(entry.kind==='folder'?entry.path:entry.path.slice(0,-1))
  }
  const trimmedName = name.trim()
  const validName = trimmedName.length > 0 && [...trimmedName].length <= 80 && !/[\p{Cc}\p{Cs}]/u.test(trimmedName)

  function announceDraft(value: boolean) {
    if (value === draft.current) return
    draft.current = value
    callbacks.current.onDirty(value)
  }

  useEffect(() => () => {
    if (draft.current) callbacks.current.onDirty(false)
    if (inCreate.current) callbacks.current.onBusy(false)
    draft.current = false
    inCreate.current = false
  }, [])

  useEffect(() => {
    if (editing || !formFocus.current || prefs.pending) return
    const target = formFocus.current === 'created' ? picker.current : opener.current
    target?.focus()
    formFocus.current = null
  }, [editing, prefs.pending])

  function adjust(action: OverviewAction, onSuccess?: () => void) {
    if (prefs.pending || editing || graphLocked) return
    if (!state) {
      if (action.kind === 'select') { setLocalMode(action.view); onSuccess?.() }
      return
    }
    if (action.kind === 'reset') {
      select(rootId)
      setFocus(rootId)
      setExpanded(new Set())
    }
    void prefs.mutate(async accept => {
      if (accept(await updateOverview(session, cursor, state.revision, action))) onSuccess?.()
    }, 'saveError')
  }

  function chooseView(view: OverviewMode) {
    if (!activeCanvas && mode === view) return
    adjust({ kind: 'select', view })
  }

  function toggle(id: string) {
    setExpanded(previous => {
      const next = new Set(previous)
      if (next.has(id)) next.delete(id)
      else next.add(id)
      return next
    })
  }

  function focusFolder(id: string) {
    if (id !== rootId && (graph.byId.get(id)?.kind !== 'folder' || graph.byId.get(id)?.state !== 'present')) return
    const leaving = activeFolder
    const leavingParent = leaving === rootId ? rootId : (graph.byId.get(leaving)?.parent ?? rootId)
    setFocus(id)
    setSelected(leaving !== rootId && id === leavingParent ? leaving : id)
    panel.close()
  }

  function finishForm(target: 'open' | 'created') {
    announceDraft(false)
    setName('')
    setEditing(false)
    formFocus.current = target
  }

  function submit() {
    if (!canCreate || !state || !validName || prefs.pending || compose.current || inCreate.current) return
    void prefs.mutate(async accept => {
      inCreate.current = true
      setCreating(true)
      callbacks.current.onBusy(true)
      try {
        const lease = await sharing(session, cursor, { type: 'status' })
        if (!canWrite(lease)) throw { code: 'READ_ONLY' }
        const created = await createCanvas(session, cursor, state.revision, trimmedName, lease.generation)
        const saved = created.canvases.at(-1)
        if (!saved) throw { code: 'INVALID_REPLY' }
        if (!inCreate.current) return
        const accepted = accept({ ...created, canvasId: saved.id })
        finishForm('created')
        if (!accepted) return
        try {
          accept(await updateOverview(session, cursor, created.revision, { kind: 'canvas', id: saved.id }))
        } catch (reason) {
          if (errorCode(reason) === 'STALE_SESSION') throw reason
          throw { code: 'CANVAS_SELECTION_FAILED' }
        }
      } finally {
        if (inCreate.current) {
          inCreate.current = false
          callbacks.current.onBusy(false)
          setCreating(false)
        }
      }
    }, 'canvasError')
  }

  function browse(location: string[]) {
    if (!editing && !creating) onBrowse(location)
  }

  const needRefresh = prefs.notice === 'preferencesError' || prefs.notice === 'stale'
  return <section className="overview" aria-labelledby={titleId}>
    <div className="ov-header">
      <div className="ov-title">
        <h2 id={titleId}>{t.title}</h2>
        <bdi title={root}>{root}</bdi>
      </div>
      {page.identity ? <span className="identity-readonly">{language==='zh'?'临时只读':'Read-only copy'}</span> : <div className="ov-actions">
        <button type="button" disabled={editing || creating || graphLocked} onClick={() => browse([])}><FolderOpen/>{t.browse}</button>
        <button type="button" ref={opener} className="ov-create-button" disabled={prefs.pending || editing || graphLocked}
          aria-disabled={!canCreate} aria-describedby={createHelp ? createHelpId : undefined} title={createHelp}
          onClick={() => { if (canCreate) { setShowPrefs(false); setEditing(true) } }}><Plus/>{t.newCanvas}</button>
        {createHelp && <span className="ov-assistive" id={createHelpId}>{createHelp}</span>}
      </div>}
    </div>
    {!editing && <div className="ov-toolbar">
      <div className="ov-view-switch" role="group" aria-label={t.views}>
        {overviewModes.map(view => {
          const Icon = viewIcons[view]
          return <button key={view} type="button" aria-label={t[view]} title={t[view]} aria-pressed={!activeCanvas && mode === view}
            aria-disabled={prefs.pending || graphLocked} onClick={() => chooseView(view)}><Icon/><span>{t[view]}</span></button>
        })}
      </div>
      <div className="ov-canvas-tools">
        <button type="button" aria-pressed={showHidden}
          title={language === 'zh' ? '显示隐藏文件' : 'Show hidden files'}
          aria-label={language === 'zh' ? '显示隐藏文件' : 'Show hidden files'}
          onClick={() => setShowHidden(v => !v)}>
          {showHidden ? <Eye/> : <EyeOff/>}
        </button>
        {!!state?.canvases.length && <select ref={picker} aria-label={t.canvases} disabled={prefs.pending || graphLocked}
          value={activeCanvas?.id ?? overviewId} onChange={event => {
            const value = event.currentTarget.value
            adjust(value === overviewId ? { kind: 'select', view: mode } : { kind: 'canvas', id: value })
          }}>
          <option value={overviewId}>{t.title}</option>
          {state.canvases.map(canvas => <option key={canvas.id} value={canvas.id}>{canvas.name}</option>)}
        </select>}
        {!page.identity&&<button type="button" aria-expanded={showPrefs} aria-controls={prefsId}
          title={t.settings} aria-label={t.settings} ref={preferenceButton} onClick={() => setShowPrefs(open => !open)}><Settings2/></button>}
      </div>
    </div>}
    <div id={prefsId} hidden={!showPrefs || editing} className="ov-preferences"
      onKeyDown={event => {
        if (event.key === 'Escape') { setShowPrefs(false); preferenceButton.current?.focus() }
      }}>
      <label>{t.defaultView}
        <select value={state?.defaultView ?? 'mindMap'} disabled={!state || prefs.pending || graphLocked}
          onChange={event => adjust({ kind: 'default', view: event.currentTarget.value as OverviewMode })}>
          {overviewModes.map(view => <option key={view} value={view}>{t[view]}</option>)}
        </select>
      </label>
      <p>{t.remembered} · <strong>{state?.remembered ? t[state.remembered] : t.noMemory}</strong></p>
      <button type="button" disabled={!state || prefs.pending || graphLocked} onClick={() => adjust({ kind: 'reset' })}>{t.reset}</button>
    </div>
    {prefs.notice && <div className="ov-alert" role="alert">
      <CircleAlert aria-hidden="true"/><span>{t[prefs.notice]}</span>
      {needRefresh && <button type="button" disabled={prefs.pending || graphLocked} onClick={onRefresh ?? prefs.reload}>{t.reload}</button>}
    </div>}

    {receipt&&receipt.id===panel.entry?.id&&<div className="ov-receipt" role={receipt.result==='failed'?'alert':'status'}>
      {t[receipt.result]}
      <button type="button" aria-label={t.dismiss} onClick={()=>setReceipt(undefined)}><X/></button>
    </div>}
    {editing ? <form className="ov-canvas-form" aria-label={t.newCanvas} onSubmit={event => { event.preventDefault(); submit() }}
      onKeyDown={event => {
        if (event.nativeEvent.isComposing || compose.current) {
          if (event.key === 'Enter') event.preventDefault()
          return
        }
        if (event.key === 'Escape' && !creating) {
          event.preventDefault()
          finishForm('open')
        }
      }}>
      <h3>{t.newCanvas}</h3>
      <label htmlFor={nameId}>{t.canvasName}</label>
      <input id={nameId} autoFocus autoComplete="off" value={name} disabled={creating}
        aria-invalid={!!name && !validName} onCompositionStart={() => { compose.current = true }}
        onCompositionEnd={() => { compose.current = false }}
        onChange={event => { setName(event.currentTarget.value); announceDraft(!!event.currentTarget.value) }}/>
      {!!name && !validName && <p className="ov-form-error" role="status">{t.nameError}</p>}
      {!canCreate && <p role="status">{t.denied}</p>}
      <div className="ov-form-actions">
        <button type="button" disabled={creating} onClick={() => finishForm('open')}>{t.cancel}</button>
        <button type="submit" className="ov-create-button" disabled={!validName || !canCreate || prefs.pending}>{t.create}</button>
      </div>
      {creating && <p role="status">{t.creating}</p>}
    </form> : activeCanvas && drawing && onRefresh ?
      <Suspense fallback={<p role="status">{t.loading}</p>}>
      <Graph restoreInboxFocus={directory?.returnFrom?.canvasId===activeCanvas.id&&directory.returnFrom.tabId===page.tabId
          ? directory.restoreInboxFocus:undefined} onTree={directory?.onTree} onInbox={directory?.onInbox} focus={drawing.focus} onOpenSmart={drawing.onOpenSmart} onJump={drawing.onJump} onPick={onPick} onBrowse={browse} pages={drawing.pages} canvas={activeCanvas} page={page} language={language} session={session}
        onDirty={dirty => { setGraphDirty(dirty); onDirty(dirty) }} onBusy={onBusy}
        onExpired={onExpired} onRefresh={onRefresh} onLocate={drawing.onLocate}
        onLocationAdvanced={drawing.onLocationAdvanced}/>
      </Suspense>
    : activeCanvas ? <section className="ov-independent" aria-label={activeCanvas.name}>
      <h3><bdi>{activeCanvas.name}</bdi></h3>
      <p role="status">{t.canvasEmpty}</p>
    </section> : <div className="ov-directory-layout" ref={panel.layout}>
    <div className="ov-body" onKeyDown={event=>{
      if(event.defaultPrevented||event.nativeEvent.isComposing||!directory)return
      if(event.key==='Escape'&&panel.close()){event.preventDefault();return}
      if(mode==='mindMap'||event.key!==' ')return
      const id=(event.target as HTMLElement).closest<HTMLElement>('[data-entry-id]')?.dataset.entryId
      if(id){event.preventDefault();togglePanel(id)}
    }} aria-busy={!source.catalog && !source.issue}>
      {source.issue === 'catalogCancelled' && <div className="ov-alert" role="status">
        <span>{t.catalogCancelled}</span>
        <button type="button" onClick={source.retry}>{t.rescan}</button>
      </div>}
      {source.issue && source.issue !== 'catalogCancelled' ? <div className="ov-empty" role="alert">
        <p>{t[source.issue]}</p>
        <button type="button" onClick={onRefresh ?? source.retry}>{t.retry}</button>
      </div> : !source.catalog ? !source.issue && <p className="ov-empty" role="status">{t.loading}</p> : <>
        {mode === 'mindMap' && <>
          {activeFolder !== rootId && <div className="ov-focus-path">
            <button type="button" aria-label={t.back} title={t.back} onClick={() => focusFolder(graph.byId.get(activeFolder)?.parent ?? rootId)}><ArrowLeft/></button>
            <bdi>{graph.byId.get(activeFolder)?.path.join(' / ')}</bdi>
          </div>}
          <DirectoryMap onMove={setSelected} reveal={reveal} onPreview={directory?togglePanel:undefined} dismiss={panel.close} storageKey={page.layoutKey} {...{ groups, language, t, graph, root, selected, expanded, select, toggle, focusFolder }} focus={activeFolder}/>
          {!graph.ordered.length && <p className="ov-map-empty" role="status">{t.empty}</p>}
        </>}
        {mode !== 'mindMap' && !graph.ordered.length && <p className="ov-empty" role="status">{t.empty}</p>}
        {!!graph.ordered.length && mode === 'tree' && <DirectoryTree onMove={setSelected} {...{ reveal, graph, t, selected, select, expanded, toggle }}/>}
        {!!graph.ordered.length && mode === 'thumbnails' &&
          <DirectoryThumbnails {...{ graph, root, t, selected, select, session, cursor }}
            folderId={activeFolder} onOpenFolder={focusFolder} revision={source.catalog.revision}/>}
        {!!graph.ordered.length && mode === 'list' &&
          <DirectoryList {...{ graph, root, t, language, selected, select }}
            folderId={activeFolder} onOpenFolder={focusFolder}/>}
        {!!graph.ordered.length && mode === 'timeline' && <DirectoryTimeline {...{ graph, t, language, selected, select }}/>}
        <div className="ov-status">
          <span>{
            (mode === 'thumbnails' || mode === 'list')
              ? `${new Intl.NumberFormat(language).format((graph.children.get(activeFolder) ?? []).length)} ${t.entries}`
              : `${new Intl.NumberFormat(language).format(graph.ordered.length)} ${t.entries}`
          }</span>
          {selectedEntry && <>
            <bdi title={selectedEntry.path.join(' / ')}>{selectedEntry.path.join(' / ')}</bdi>
            {(mode === 'mindMap' || mode === 'thumbnails' || mode === 'list') && selectedEntry.kind === 'folder' && selectedEntry.id !== activeFolder &&
              <button type="button" aria-label={t.focus} title={t.focus} onClick={() => focusFolder(selectedEntry.id)}><ArrowDownRight/></button>}
            {directory&&!panel.entry&&<button type="button" aria-label={inspectorCopy[language].details}
              title={inspectorCopy[language].details} onClick={()=>togglePanel(selectedEntry.id)}><Info/></button>}
            {!page.identity&&!panel.entry&&<button type="button" aria-label={t.locate} title={t.locate} onClick={locateEntry}><FolderOpen/></button>}
          </>}
          {candidate && candidate.state !== 'present' && <span data-state={candidate.state}>{t[candidate.state]}</span>}
        </div>
      </>}
    </div>
    {panel.entry&&source.catalog&&directory&&<DirectoryInspector session={session} page={page}
      entry={panel.entry} language={language} revision={source.catalog.revision}
      metadata={!!metadata} links={directory.links} locked={graphLocked||prefs.pending}
      pinned={panel.pinned} onPin={panel.pin} onClose={panel.close} onExpired={onExpired}
      onLocate={locateEntry} onCollect={page.tabId&&directory.onCollect?collect:undefined}
      onTree={()=>{if(panel.entry)showTree(panel.entry.id)}} onJump={drawing?.onJump}/>}
    </div>}
  </section>
}
