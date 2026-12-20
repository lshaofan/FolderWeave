import { useEffect, useId, useRef, useState, type CSSProperties } from 'react'
import { ChevronRight, Crosshair, FolderSearch, FolderTree, Pencil, Pin, PinOff, Trash2, X } from 'lucide-react'
import { edgeKinds, type Drawing, type EdgeKind, type EdgeStyle, type Edit, type GraphEdge, type GraphNode, type NodeStyle } from '../bridge/graph'
import { canReadRelationLabel } from './Appearance'
import { nodeName, type GraphCopy } from './copy'
import { dismissOnEscape, FormActions, sourceBacked } from './NodeEditor'
import { panelCopy } from './panel/copy'
import { RelationStyleFields } from './panel/RelationStyleFields'
import { NodePreview } from './panel/NodePreview'
import { NodeStyleEditor } from './panel/NodeStyleEditor'
import { PanelResize, usePanelWidth } from './panel/PanelResize'
import { smartGraphCopy } from './SmartTargets'
import { Backlinks, type BacklinkNavigation } from './Backlinks'
import { NodeAttachments } from './panel/NodeAttachments'
import { NodeTags } from './panel/NodeTags'
import '../styles/relations.css'
import '../styles/graph-detail-links.css'

type RelationValues = Pick<GraphEdge, 'kind' | 'from' | 'to'> & { style: EdgeStyle }

type EditorProps = {
  drawing: Drawing | undefined
  selected?: string
  edge?: GraphEdge
  language?: 'zh' | 'en'
  values?: RelationValues
  onChange?: (values: RelationValues) => void
  t: GraphCopy
  busy: boolean
  disabled: boolean
  obscured: boolean
  onCancel: () => void
  onConnect: (edit: Edit) => void
}

export function RelationEditor({ drawing, selected, edge, language = 'zh', values, onChange, t, busy, disabled, obscured, onCancel, onConnect }: EditorProps) {
  const p = panelCopy[language]
  const [initial, setInitial] = useState<RelationValues>(() => ({
    kind: edge?.kind ?? 'hierarchy', from: edge?.from ?? selected ?? '', to: edge?.to ?? '', style: edge?.style ?? {},
  }))
  const current = values ?? initial
  const { kind, from, to, style } = current
  function update(change: Partial<RelationValues>) { (onChange ?? setInitial)({ ...current, ...change }) }
  const nodes = drawing?.nodes ?? []
  const conflict = !!edge && (JSON.stringify(drawing?.edges.find(item => item.id === edge.id)) !== JSON.stringify(edge)
    || nodes.some(node => (node.id === edge.from || node.id === edge.to) && node.state === 'unavailable'))
  const valid = from !== to && nodes.some(node => node.id === from && (!edge || node.state !== 'unavailable'))
    && nodes.some(node => node.id === to && (!edge || node.state !== 'unavailable'))
    && !drawing?.edges.some(item => item.id !== edge?.id && item.kind === kind && item.from === from && item.to === to)
  const validStyle = (!style.color || /^#[0-9a-f]{6}$/i.test(style.color))
    && (style.width === undefined || Number.isInteger(style.width) && style.width >= 1 && style.width <= 8)
    && (!style.label || style.label.trim().length > 0 && [...style.label].length <= 80 && !/[\p{Cc}\p{Cs}]/u.test(style.label))
  const title = edge ? p.editRelation : t.addRelation
  const blocked = disabled || busy || conflict || !valid || !validStyle

  if (obscured) return null

  return <form className={edge ? 'fw-graph-detail-form' : 'fw-graph-panel'} aria-label={title}
    onKeyDown={event => dismissOnEscape(event, busy, onCancel)} onSubmit={event => {
      event.preventDefault()
      if (blocked) return
      if (edge) onConnect({ op: 'revise', id: edge.id, kind, from, to, style })
      else onConnect({ op: 'connect', kind, from, to })
    }}>
    <h4>{title}</h4>
    <fieldset disabled={disabled || busy}>
      <label>{t.relationKind}<select value={kind} autoFocus onChange={event => update({ kind: event.currentTarget.value as EdgeKind })}>
        {edgeKinds.map(value => <option key={value} value={value}>{t[value]}</option>)}
      </select></label>
      <label>{t.from}<select value={from} onChange={event => update({ from: event.currentTarget.value })}>
        <option value="">{t.chooseNode}</option>
        {nodes.map(node => <option key={node.id} value={node.id} disabled={node.id === to || !!edge && node.state === 'unavailable'}>{nodeName(node, t)}</option>)}
      </select></label>
      <label>{t.to}<select value={to} onChange={event => update({ to: event.currentTarget.value })}>
        <option value="">{t.chooseNode}</option>
        {nodes.map(node => <option key={node.id} value={node.id} disabled={node.id === from || !!edge && node.state === 'unavailable'}>{nodeName(node, t)}</option>)}
      </select></label>
      {edge && <RelationStyleFields p={p} style={style} onChange={style => update({ style })}/>}
    </fieldset>
    {conflict && <p role="alert">{p.conflict}</p>}
    {!validStyle && <p role="alert">{p.invalid}</p>}
    {edge ? <div className="fw-graph-actions">
      <button type="button" disabled={disabled || busy || conflict || !Object.keys(style).length} onClick={() => update({ style: {} })}>{p.resetRelation}</button>
      <button type="button" disabled={busy} onClick={onCancel}>{t.cancel}</button>
      <button className="fw-graph-primary" type="submit" disabled={blocked}>{p.saveRelation}</button>
    </div> : <FormActions t={t} busy={busy} disabled={blocked} onCancel={onCancel}/>}
  </form>
}

type DetailProps = {
  drawing: Drawing; node: GraphNode; t: GraphCopy; busy: boolean; canEdit: boolean
  onEdit: (edit: Edit, onSaved?: () => void) => void; onLocate: () => void
  language?: 'zh' | 'en'; obscured?: boolean; preview?: boolean; storageKey?: string; pinned?: boolean
  scope?: Parameters<typeof NodePreview>[0]['scope']
  sourceCursor?: string; onSourceExpired?: () => void
  onDraftChange?: (dirty: boolean) => void; onPinChange?: (pinned: boolean) => void
  onOpenNode?: (id: string) => void; onOpenTree?: () => void; onClose?: () => void
  focusedEdge?: string
  onOpenSmart?: (id: string) => void
  backlinks?: BacklinkNavigation
  onPreviewChange?: (active: boolean) => void; onFocusNode?: () => void
}
const detailTabs = ['properties', 'preview', 'style', 'attachments', 'tags', 'backlinks'] as const
type DetailTab = typeof detailTabs[number]
type Draft = { kind: 'relation'; nodeId: string; edge: GraphEdge; values: RelationValues }
  | { kind: 'style'; nodeId: string; original?: NodeStyle; style: NodeStyle }

export function NodeDetails({ drawing, node, t, busy, canEdit, onEdit, onLocate, language = 'zh', obscured,
  onDraftChange, onClose, onOpenNode, onPinChange, pinned, preview, storageKey, scope, onPreviewChange, onFocusNode,
  focusedEdge, onOpenSmart, backlinks, sourceCursor, onSourceExpired, onOpenTree }: DetailProps) {
  const p = panelCopy[language]
  const [tab, setTab] = useState<DetailTab>(preview ? 'preview' : 'properties')
  const [draft, setDraft] = useState<Draft>()
  const resize = usePanelWidth(storageKey)
  const tabsId = useId()
  const tabBar = useRef<HTMLDivElement>(null)
  const relationRow = useRef<HTMLLIElement>(null)
  const draftCallback = useRef(onDraftChange)
  draftCallback.current = onDraftChange
  const ready = node.state === 'ready'
  const writable = drawing.canSave && canEdit
  const byId = new Map(drawing.nodes.map(item => [item.id, item]))
  const draftEdge = draft?.kind === 'relation' ? draft.edge : undefined
  const canReadDraft = !draftEdge || canReadRelationLabel(byId.get(draftEdge.from), byId.get(draftEdge.to))
  const canKeepDraft = drawing.canSave && ready && canReadDraft && (!draft || draft.nodeId === node.id)
  const editing = canKeepDraft ? draft : undefined
  const dirty = !!draft
  useEffect(() => {
    if (!dirty) return
    draftCallback.current?.(true)
    return () => draftCallback.current?.(false)
  }, [dirty])
  useEffect(() => {
    if (!obscured && !canKeepDraft) setDraft(undefined)
  }, [obscured, canKeepDraft])
  const previousPreview = useRef(preview)
  useEffect(() => {
    if (preview && !dirty) setTab('preview')
    else if (!preview && previousPreview.current) setTab(current => current === 'preview' ? 'properties' : current)
    previousPreview.current = preview
  }, [preview, dirty])
  useEffect(() => {
    if (focusedEdge && !dirty) setTab('properties')
  }, [focusedEdge, dirty])
  useEffect(() => {
    if (focusedEdge && tab === 'properties') relationRow.current?.scrollIntoView?.({ block: 'nearest' })
  }, [focusedEdge, tab])

  if (obscured) return null
  const linked = !node.capture && sourceBacked(node.kind)
  const source = ready && !node.capture && scope?.session && node.source?.tabId && node.source.recordId && sourceCursor
    ? { session: scope.session, cursor: sourceCursor, recordId: node.source.recordId } : undefined
  const smartId = ready ? node.smartId : undefined
  const incident = drawing.edges.filter(edge => edge.from === node.id || edge.to === node.id)
  const incoming = ready ? incident.filter(edge => edge.to === node.id && byId.get(edge.from)?.state === 'ready') : []
  const available = detailTabs.filter(key => {
    switch (key) {
      case 'properties': return true
      case 'preview': return ready || preview
      default: return ready
    }
  })
  const active = available.includes(tab) ? tab : 'properties'
  const name = nodeName(node, t)
  const remove = linked || smartId ? t.removeLink : t.removeNode
  const cancel = () => setDraft(undefined)
  function writeStyle(style: NodeStyle) {
    setDraft({ kind: 'style', nodeId: node.id, original: editing?.kind === 'style' ? editing.original : node.style, style })
  }
  function save(edit: Edit) { if (writable) onEdit(edit, cancel) }
  function selectTab(next: DetailTab) {
    if (active === next) return
    setTab(next)
    if (active === 'preview' || next === 'preview') onPreviewChange?.(next === 'preview')
  }

  return <div className="fw-graph-detail-layout" data-preview={active === 'preview'} style={{ '--fw-panel-width': `${resize.width}px` } as CSSProperties}
    onKeyDown={event => {
      if (dirty) return
      if (active === 'preview') dismissOnEscape(event, busy, () => { selectTab('properties'); onFocusNode?.() })
      else if (onClose) dismissOnEscape(event, busy, onClose)
    }}>
    <PanelResize label={p.resize} {...resize}/>
    <aside className="fw-graph-panel fw-graph-detail" aria-label={t.details}>
      <header className="fw-graph-detail-heading">
        <div className="fw-graph-detail-title">
          <h4><bdi title={name}>{name}</bdi></h4>
          <small>{smartId ? t.smartNode : node.state === 'ready' ? t[node.kind] : t[node.state]}</small>
        </div>
        {onPinChange && <button type="button" aria-label={p.pin} title={pinned ? p.unpin : p.pin} aria-pressed={!!pinned}
          disabled={busy || dirty} onClick={() => onPinChange(!pinned)}>{pinned ? <PinOff aria-hidden="true"/> : <Pin aria-hidden="true"/>}</button>}
        {onClose && <button type="button" aria-label={p.close} title={p.close} disabled={busy || dirty} onClick={onClose}><X aria-hidden="true"/></button>}
      </header>
      <div className="fw-graph-detail-tabs" ref={tabBar} role="tablist" aria-label={p.tabs} onKeyDown={event => {
        if (dirty || busy) return
        const index = available.indexOf(active)
        const last = available.length - 1
        const next = event.key === 'ArrowLeft' ? (index + last) % available.length
          : event.key === 'ArrowRight' ? (index + 1) % available.length : event.key === 'Home' ? 0 : event.key === 'End' ? last : -1
        if (next < 0) return
        const target = available[next]
        if (!target) return
        event.preventDefault()
        selectTab(target)
        tabBar.current?.querySelector<HTMLButtonElement>(`[data-tab="${target}"]`)?.focus()
      }}>
        {available.map(key => <button type="button" key={key} role="tab" data-tab={key}
          id={`${tabsId}-${key}`} aria-controls={`${tabsId}-panel`} aria-selected={active === key} tabIndex={active === key ? 0 : -1}
          disabled={(dirty || busy) && active !== key} onClick={() => selectTab(key)}>{p[key]}</button>)}
      </div>
      <div className="fw-graph-detail-content" role="tabpanel" tabIndex={0} id={`${tabsId}-panel`} aria-labelledby={`${tabsId}-${active}`}>
        {active === 'properties' && (editing?.kind === 'relation'
          ? <RelationEditor {...{ drawing, language, t, busy }} edge={editing.edge} values={editing.values} onChange={values => setDraft({ ...editing, values })} obscured={false}
            disabled={!writable} onCancel={cancel} onConnect={save}/>
          : <>
            {smartId && onOpenSmart ? <button type="button" disabled={busy} onClick={() => onOpenSmart(smartId)}>
              <FolderSearch aria-hidden="true"/>{smartGraphCopy[language].open}
            </button> : node.state !== 'unavailable' && <button type="button" disabled={busy} onClick={onLocate}>
              <Crosshair aria-hidden="true"/>{linked ? t.locateSource : t.locateOnCanvas}
            </button>}
            {source && onOpenTree && <button type="button" disabled={busy || dirty} onClick={onOpenTree}>
              <FolderTree aria-hidden="true"/>{p.openTree}
            </button>}
            {incident.length > 0 && <div className="fw-graph-relations">
              <h4>{t.relations}</h4>
              <ul>{incident.map(edge => {
                const from = byId.get(edge.from), to = byId.get(edge.to)
                if (!from || !to) return null
                const endpoints = `${nodeName(from, t)} → ${nodeName(to, t)}`
                const label = `${t[edge.kind]} · ${endpoints}`
                const readable = canReadRelationLabel(from, to)
                const readableStyle = readable ? edge.style : undefined
                return <li key={edge.id} aria-current={focusedEdge === edge.id ? true : undefined}
                  data-relation-selected={focusedEdge === edge.id} ref={focusedEdge === edge.id ? relationRow : undefined}>
                  <div>
                    <small>{t[edge.kind]}{readableStyle?.hidden ? ` · ${p.hiddenState}` : ''}</small>
                    <bdi title={endpoints}>{endpoints}</bdi>
                    {readableStyle?.label && <small><bdi title={readableStyle.label}>{readableStyle.label}</bdi></small>}
                  </div>
                  {ready && readable &&
                    <button type="button" disabled={!writable || busy} title={p.editRelation} aria-label={`${p.editRelation} · ${label}`}
                      onClick={() => setDraft({ kind: 'relation', nodeId: node.id, edge, values: {
                        kind: edge.kind, from: edge.from, to: edge.to, style: edge.style ?? {},
                      } })}><Pencil aria-hidden="true"/></button>}
                  <button type="button" disabled={!writable || busy} title={t.removeRelation} aria-label={`${t.removeRelation} · ${label}`}
                    onClick={() => onEdit({ op: 'disconnect', id: edge.id })}><Trash2 aria-hidden="true"/></button>
                </li>
              })}</ul>
            </div>}
            <button type="button" className="fw-graph-danger" disabled={!writable || busy}
              onClick={() => onEdit({ op: 'remove', id: node.id })}><Trash2 aria-hidden="true"/>{remove}</button>
          </>)}
        {active === 'preview' && <NodePreview {...{ node, scope, t, p }} revision={drawing.revision}/>}
        {active === 'attachments' && <NodeAttachments {...{ node, byId, incident, t, p, onOpenNode }} disabled={busy || dirty}/>}
        {active === 'tags' && <NodeTags p={p} nodeTag={node.style?.tag} source={source} revision={drawing.revision} onExpired={onSourceExpired}/>}
        {active === 'style' && <NodeStyleEditor {...{ t, p, busy }} disabled={!writable}
          style={(editing?.kind === 'style' ? editing.style : node.style) ?? {}} pending={editing?.kind === 'style'}
          conflict={editing?.kind === 'style' && JSON.stringify(editing.original ?? {}) !== JSON.stringify(node.style ?? {})}
          onChange={writeStyle} onCancel={cancel} onSubmit={style => save({ op: 'decorate', id: node.id, style })}/>}
        {active === 'backlinks' && (backlinks && scope ? <Backlinks language={language} session={scope.session}
          origin={{ tabId: backlinks.tabId, canvasId: scope.canvasId, nodeId: node.id, revision: drawing.revision }}
          navigation={backlinks} disabled={busy || dirty}/> : incoming.length ? <ul className="fw-graph-backlinks">{incoming.map(edge => {
          const source = byId.get(edge.from)!
          const label = nodeName(source, t)
          return <li key={edge.id}>{onOpenNode ? <button type="button" title={label}
            onClick={() => onOpenNode(source.id)}><bdi>{label}</bdi></button> : <bdi>{label}</bdi>}<small>{t[edge.kind]}</small></li>
        })}</ul> : <p role="status">{p.noBacklinks}</p>)}
      </div>
    </aside>
  </div>
}

export function GraphBreadcrumbs({ breadcrumbs, canvasName, language, onNavigate, disabled }: {
  breadcrumbs: readonly string[]; canvasName: string; language: 'zh' | 'en'; onNavigate?: (index: number) => void; disabled?: boolean
}) {
  return <nav className="fw-graph-breadcrumbs" aria-label={panelCopy[language].breadcrumbs}>
    <ol>{breadcrumbs.map((part, index) => <li key={index}>
      {onNavigate ? <button type="button" disabled={disabled} title={part}
        onClick={() => onNavigate(index)}><bdi>{part}</bdi></button> : <bdi title={part}>{part}</bdi>}
      <ChevronRight aria-hidden="true"/>
    </li>)}<li aria-current="page"><bdi title={canvasName}>{canvasName}</bdi></li></ol>
  </nav>
}
