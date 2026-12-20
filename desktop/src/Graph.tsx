import { useEffect, useRef, useState, type DragEvent } from 'react'
import { ClipboardPlus, FolderSearch, GitFork, Inbox, Plus } from 'lucide-react'
import type { FolderPage } from './bridge/folder'
import type { Drawing, Edit, GraphNode, GraphSource, Location, NodeKind } from './bridge/graph'
import type { GraphHit } from './bridge/graphSearch'
import { Capture } from './graph/Capture'
import { useCapture } from './graph/useCapture'
import { TopicEditor, type TopicEdit } from './graph/TopicEditor'
import { GraphBoard } from './graph/Board'
import { graphCopy } from './graph/copy'
import { NodeEditor, sourceBacked } from './graph/NodeEditor'
import { GraphBreadcrumbs, NodeDetails, RelationEditor } from './graph/Relations'
import { useGraph } from './graph/useGraph'
import { SmartTargets, smartGraphCopy, smartTransfer, useSmartTargets } from './graph/SmartTargets'
import './styles/graph.css'
import './styles/graph-smart.css'

type Props = {
  session: string
  page: FolderPage
  pages: FolderPage[]
  canvas: { id: string; name: string }
  language: 'zh' | 'en'
  onDirty: (dirty: boolean) => void
  onBusy: (busy: boolean) => void
  onExpired: () => void
  onRefresh: () => void
  onLocate: (target: Location, kind: NodeKind) => void | Promise<void>
  onPick?: () => Promise<FolderPage | undefined>
  onBrowse?: (path:string[]) => void
  onLocationAdvanced?: (target: Location, previousCursor: string) => void
  focus?: GraphHit
  onOpenSmart?: (id: string) => void
  onJump?: (hit: GraphHit) => void
  onTree?: (source: GraphSource) => void
  onInbox?: (target: { tabId: string; canvasId: string; parent?: string }) => void
  restoreInboxFocus?: () => void
}

export function Graph(props: Props) {
  return <OpenGraph key={JSON.stringify([props.session, props.page.cursor, props.canvas.id])} {...props}/>
}

function OpenGraph({ session, page, pages, canvas, language, onDirty, onBusy, onExpired, onRefresh, onLocate,
  onLocationAdvanced, onPick, onBrowse, focus, onJump, onOpenSmart, onTree, onInbox, restoreInboxFocus }: Props) {
  const t = graphCopy[language]
  const s = smartGraphCopy[language]
  const scope = { session, cursor: page.cursor, canvasId: canvas.id }
  const storageKey = page.identity ? undefined : JSON.stringify([page.layoutKey,canvas.id])
  const [editing, setEditing] = useState<'add' | 'connect' | 'capture' | 'topic'>()
  const [topic,setTopic] = useState<TopicEdit>()
  const [reveal,setReveal] = useState<{id:string; relatedId?: string}>()
  const [relationFocus, setRelationFocus] = useState<{ id: string; revision: string }>()
  const [badFocus, setBadFocus] = useState<GraphHit>()
  const consumedFocus = useRef<GraphHit | undefined>(undefined)
  const [preview,setPreview] = useState(false)
  const [pinned,setPinned] = useState<string>()
  const [panelDirty,setPanelDirty] = useState(false)
  const [smartOpen, setSmartOpen] = useState(false)
  const smartButton = useRef<HTMLButtonElement>(null)
  const inboxButton = useRef<HTMLButtonElement>(null)
  const restoredInboxFocus = useRef(false)
  const smartDrag = useRef<string | undefined>(undefined)
  const awaitingSmart = useRef<{ id: string; baseline: ReadonlySet<string>; revision: string } | undefined>(undefined)
  const previous = useRef<{drawing:Drawing;node:GraphNode} | undefined>(undefined)
  const [selected, setSelected] = useState<string>()
  const draft = useRef(false)
  const dirty = useRef(onDirty)
  dirty.current = onDirty
  const opener = useRef<HTMLElement | null>(null)
  const selectedButton = useRef<HTMLButtonElement | null>(null)
  const restoreFocus = useRef(false)
  const model = useGraph({ session, page, pages, canvasId: canvas.id, onBusy, onLocate, onLocationAdvanced, onExpired: () => {
    close()
    onExpired()
  } })
  const { drawing, obscured, notice, pending, busy, locating } = model
  const node = drawing?.nodes.find(item => item.id === (pinned??selected))
  const source = node?.state === 'ready' && !node.capture ? node.source : undefined
  const sourceCursor = source?.tabId && source.recordId ? pages.find(folder => folder.tabId === source.tabId)?.cursor : undefined
  if(drawing)previous.current=node?{drawing,node}:undefined
  const panel = previous.current
  const blocked=!!editing||panelDirty||busy||locating
  const focusedEdge = relationFocus?.revision === drawing?.revision ? relationFocus?.id : undefined
  const capture = useCapture(drawing,blocked || smartOpen,trigger=>begin('capture',trigger),close)
  const smart = useSmartTargets(session, smartOpen && !obscured && !!drawing, model.expire)
  useEffect(() => {
    smartDrag.current = undefined
  }, [obscured, smartOpen, smart.loading])
  useEffect(() => {
    const command = awaitingSmart.current
    if (!command || !drawing || drawing.revision === command.revision) return
    awaitingSmart.current = undefined
    const created = drawing.nodes.find(item => item.smartId === command.id && item.state === 'ready' && !command.baseline.has(item.id))
    if (created) {
      setPinned(undefined)
      selectNode(created.id)
      setReveal({ id: created.id })
    }
  }, [drawing])
  useEffect(() => {
    if (!focus || consumedFocus.current === focus || blocked || obscured || !drawing) return
    consumedFocus.current = focus
    if (focus.tabId !== page.tabId || focus.canvasId !== canvas.id || focus.revision !== drawing.revision) {
      setBadFocus(focus)
      return
    }
    if (focus.kind === 'canvas') {
      setBadFocus(undefined)
      return
    }
    const edge = focus.kind === 'edge' ? drawing.edges.find(item => item.id === focus.edgeId) : undefined
    const id = edge?.from ?? focus.nodeId
    const match = drawing.nodes.find(item => item.id === id && item.state === 'ready')
    if (!match || (focus.kind === 'topic' && match.kind !== 'topic') ||
      (focus.kind === 'edge' && (!edge || !drawing.nodes.some(item => item.id === edge.to && item.state === 'ready')))) {
      setBadFocus(focus)
      return
    }
    setPinned(undefined)
    setSmartOpen(false)
    selectNode(match.id)
    if (edge) setRelationFocus({ id: edge.id, revision: drawing.revision })
    setReveal({ id: match.id, relatedId: edge?.to })
  }, [focus, blocked, obscured, drawing, page.tabId, canvas.id])
  useEffect(()=>{
    if(drawing && pinned && !node)setPinned(undefined)
  },[drawing,pinned,node])
  useEffect(()=>{
    if(notice==='sessionExpired'){previous.current=undefined;capture.clear();setTopic(undefined);setPinned(undefined)}
  },[notice])
  const canEdit = !!drawing?.canSave && !busy && !locating
  const inboxDisabled = !page.tabId || !canEdit || obscured || blocked || smartOpen
  const canReadAgain = notice === 'stale' || notice === 'readError' || notice === 'sourceChanged' || notice === 'savedRefreshError'

  useEffect(() => {
    if (!restoreInboxFocus) {
      restoredInboxFocus.current = false
      return
    }
    if (restoredInboxFocus.current || (pending && !obscured && onInbox)) return
    restoredInboxFocus.current = true
    if (!inboxDisabled) inboxButton.current?.focus()
    restoreInboxFocus()
  }, [restoreInboxFocus, pending, obscured, onInbox, inboxDisabled])

  useEffect(() => () => {
    if (draft.current) dirty.current(false)
    draft.current = false
  }, [])

  useEffect(() => {
    if (!editing && canEdit && restoreFocus.current) {
      restoreFocus.current = false
      opener.current?.focus()
    }
  }, [editing, canEdit])

  function begin(kind: 'add' | 'connect' | 'capture' | 'topic', trigger: HTMLElement) {
    opener.current = trigger
    draft.current = true
    onDirty(true)
    setEditing(kind)
  }

  function close() {
    if (!draft.current) return
    draft.current = false
    dirty.current(false)
    restoreFocus.current = true
    setEditing(undefined)
    setTopic(undefined)
  }

  function submit(edit: Edit, onSaved?:()=>void) {
    if (!drawing || !canEdit) return
    model.apply(drawing.revision, edit, () => { close(); onSaved?.() })
  }

  function selectNode(id?:string) {
    setPreview(false)
    setSelected(id)
    setReveal(undefined)
    setRelationFocus(undefined)
    setBadFocus(undefined)
  }

  function action(kind:'child'|'sibling'|'rename'|'preview'|'exit',id?:string){
    if(blocked||smartOpen||!drawing)return
    if(kind==='exit'){setPinned(undefined);selectNode();return}
    const target=drawing.nodes.find(n=>n.id===(id??selected))
    if(!target)return
    setPinned(undefined)
    selectNode(target.id)
    if(kind==='preview'){setPreview(!preview||selected!==target.id);return}
    if(!canEdit||target.state==='unavailable')return
    if(kind==='rename'&&(sourceBacked(target.kind)||target.capture||target.smartId||!target.label))return
    const parent=kind==='child'?target.id:drawing.edges.find(e=>e.kind==='hierarchy'&&e.to===target.id)?.from
    setTopic({kind,id:target.id,label:kind==='rename'?target.label??'':'',revision:drawing.revision,parent})
    begin('topic',selectedButton.current??document.body)
  }

  function locate(node: GraphNode) {
    if (sourceBacked(node.kind) && !node.capture) model.locate(node)
    else {
      selectNode(node.id)
      setReveal({id:node.id})
      if(selected===node.id)selectedButton.current?.focus()
    }
  }

  function closeSmart() {
    setSmartOpen(false)
    requestAnimationFrame(() => smartButton.current?.focus())
  }

  function openInbox() {
    if (!onInbox || !page.tabId || !drawing || inboxDisabled) return
    const parent = drawing.nodes.find(item => item.id === selected && item.kind === 'topic' && item.state === 'ready')?.id
    onInbox({ tabId: page.tabId, canvasId: canvas.id, ...(parent ? { parent } : {}) })
  }

  function addSmart(id: string, parentId?: string) {
    if (!smartOpen || obscured || blocked || !canEdit || !drawing || !smart.targets.some(item => item.id === id)) return
    const parent = drawing.nodes.find(item => item.id === parentId && item.kind === 'topic' && item.state === 'ready')
    const baseline = new Set(drawing.nodes.map(item => item.id))
    model.apply(drawing.revision, { op: 'smart', id, ...(parent ? { parent: parent.id } : {}) }, () => {
      awaitingSmart.current = { id, baseline, revision: drawing.revision }
      setSmartOpen(false)
    })
  }

  function smartDrop(event: DragEvent<HTMLElement>, drop: boolean) {
    if (!Array.from(event.dataTransfer.types ?? []).includes(smartTransfer)) {
      if (drop) capture.onDrop(event)
      else capture.onDragOver(event)
      return
    }
    event.preventDefault()
    const target = event.target instanceof Element ? event.target : null
    const id = smartDrag.current
    const allowed = !!id && smartOpen && !smart.loading && canEdit && !blocked &&
      !!target?.closest('.fw-graph-board') && smart.targets.some(item => item.id === id)
    event.dataTransfer.dropEffect = allowed ? 'copy' : 'none'
    if (!drop) return
    smartDrag.current = undefined
    if (allowed && event.dataTransfer.getData(smartTransfer) === id) {
      addSmart(id, target?.closest<HTMLElement>('[data-node-id]')?.dataset.nodeId)
    }
  }

  return <section className="fw-graph" onDragOver={event => smartDrop(event, false)} onDrop={event => smartDrop(event, true)}
    aria-label={obscured ? t.canvas : canvas.name}>
    <header className="fw-graph-header">
      {!obscured && <GraphBreadcrumbs breadcrumbs={page.breadcrumbs} canvasName={canvas.name} language={language}
        disabled={blocked} onNavigate={onBrowse ? index=>onBrowse(page.breadcrumbs.slice(1,index+1)) : undefined}/>}
      {drawing && !drawing.canSave && <small role="status">{t.readOnly}</small>}
      {(busy || locating) && <small role="status">{busy ? t.saving : t.locating}</small>}
      <div className="fw-graph-actions">
        {onInbox && <button type="button" ref={inboxButton} aria-label={t.openInbox} title={t.openInbox}
          disabled={inboxDisabled} onClick={openInbox}><Inbox aria-hidden="true"/></button>}
        {onOpenSmart && <button type="button" ref={smartButton} aria-label={s.title} title={s.title} aria-expanded={smartOpen}
          disabled={obscured || blocked || !canEdit} onClick={() => smartOpen ? closeSmart() : setSmartOpen(true)}>
          <FolderSearch aria-hidden="true"/></button>}
        <button type="button" disabled={!canEdit || blocked || smartOpen} title={language==='zh'?'收集到画布':'Collect on canvas'}
          aria-label={language==='zh'?'收集到画布':'Collect on canvas'} onClick={e=>capture.open(e.currentTarget,selected)}>
          <ClipboardPlus aria-hidden="true"/></button>
        <button type="button" disabled={!canEdit || !drawing || drawing.nodes.length < 2 || blocked || smartOpen}
          onClick={event => begin('connect', event.currentTarget)}><GitFork aria-hidden="true"/>{t.addRelation}</button>
        <button className="fw-graph-primary" type="button" disabled={!canEdit || blocked || smartOpen}
          onClick={event => begin('add', event.currentTarget)}><Plus aria-hidden="true"/>{t.addNode}</button>
      </div>
    </header>
    {!obscured && notice && <div className="fw-graph-alert" role="alert">
      <span>{t[notice]}</span>
      {canReadAgain && !model.needsPageRefresh && <button type="button" disabled={busy} onClick={model.reload}>{t.reload}</button>}
      {model.needsPageRefresh && <button type="button" onClick={() => { close(); onRefresh() }}>{t.reload}</button>}
    </div>}
    {!obscured && focus && badFocus === focus && <div className="fw-graph-alert" role="alert">
      {s.stale}
    </div>}
    <div className="fw-graph-body" onPaste={capture.onPaste}>
      {obscured ? <div className="fw-graph-board"><p className="fw-graph-empty" role="status">{t.obscured}</p></div>
        : <GraphBoard {...{ drawing, pending, selected, selectedButton, t, focusedEdge }}
            reveal={reveal?.relatedId && !focusedEdge ? undefined : reveal} blocked={blocked} storageKey={storageKey} language={language} onAction={action}
            onDismissPreview={()=>{if(!preview||blocked)return false;setPreview(false);return true}}
            onSelect={item => selectNode(item.id)}/>}
      {smartOpen && !obscured && !!drawing ?
        <SmartTargets {...{language,busy}} source={smart} disabled={!canEdit || blocked} drag={smartDrag}
          onClose={closeSmart} onAdd={id => addSmart(id, selected)}/>
        : editing==='capture' && capture.queue && capture.active ?
        <Capture key={capture.queue.index+'-'+capture.active.type} {...{language,scope,page,pages,busy,onPick}} obscured={obscured||(!drawing&&pending)}
          disabled={!canEdit} item={capture.active} parent={capture.queue.parent}
          onChoose={capture.choose} onKeep={capture.queue.directory?capture.keep:undefined} serial={model.serial} subscriptionId={model.subscriptionId}
          position={capture.queue.items.length>1?(capture.queue.index+1)+' / '+capture.queue.items.length:''}
          changed={!!drawing && ((!!capture.queue.revision && capture.queue.revision!==drawing.revision) ||
            !!capture.queue.parent && !drawing.nodes.some(n=>n.id===capture.queue?.parent&&n.kind==='topic'))}
          onSave={edit=>{if(drawing&&canEdit)model.apply(drawing.revision,edit,()=>capture.advance(true))}}
          onCancel={capture.cancel} onExpired={model.expire} onSkip={capture.queue.items.length>1?()=>capture.advance():undefined}/>
        : editing==='topic' && topic ? <TopicEditor {...{topic,t,language,busy,obscured}} changed={!!drawing&&drawing.revision!==topic.revision}
          disabled={!canEdit} onCancel={close} onSave={submit}/>
        : editing === 'add' ? <NodeEditor {...{ scope, page, pages, t, obscured }} revision={drawing?.revision} serial={model.serial}
        subscriptionId={model.subscriptionId}
        disabled={!canEdit} busy={busy} onAdd={submit} onCancel={close} onExpired={model.expire}/>
        : editing === 'connect' ? <RelationEditor {...{ drawing, selected, t, obscured, language }} disabled={!canEdit}
          busy={busy} onConnect={submit} onCancel={close}/>
        : panel && <NodeDetails key={panel.node.id} scope={scope} {...panel} {...{ t, canEdit, language, preview, storageKey, focusedEdge }}
          onOpenSmart={onOpenSmart} sourceCursor={sourceCursor} onSourceExpired={model.expire}
          onOpenTree={onTree && source && sourceCursor ? () => { if (!obscured && !blocked) onTree(source) } : undefined}
          backlinks={page.tabId && onJump ? { tabId: page.tabId, onJump, onExpired: model.expire } : undefined}
          obscured={!drawing||obscured} busy={busy || locating}
          onDraftChange={value=>{setPanelDirty(value);onDirty(value||draft.current)}}
          onPreviewChange={setPreview} onFocusNode={()=>requestAnimationFrame(()=>{
            if(selectedButton.current?.dataset.nodeId===selected)selectedButton.current?.focus()
          })}
          onClose={()=>{setPinned(undefined);selectNode()}}
          pinned={!!pinned} onPinChange={value=>setPinned(value?panel.node.id:undefined)}
          onOpenNode={id=>{
            if (obscured || blocked || !drawing?.nodes.some(item => item.id === id && item.state === 'ready')) return
            setPinned(undefined);selectNode(id);setReveal({id})
          }}
          onEdit={submit} onLocate={() => {if(node)locate(node)}}/>}
    </div>
  </section>
}
