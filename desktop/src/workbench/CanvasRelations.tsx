import { useLayoutEffect, useRef, useState } from 'react'
import { EyeOff, Link2, Redo2, Undo2 } from 'lucide-react'
import { errorCode } from '../bridge/errors'
import { hubTargetResolve, type CanvasEndpoint, type CanvasPort, type HubCanvasLink, type HubProject, type HubProjectCanvasMeta } from '../bridge/hub'

type Side = 'from' | 'to'
type Choice = { key: string; displayKey?: string; target?: CanvasEndpoint; folderId?: string; pending?: boolean }
type Draft = {
  link: Omit<HubCanvasLink, 'fromKey' | 'fromTarget' | 'toKey' | 'toTarget'>
  revision: number
  from?: Choice
  to?: Choice
  picking?: Side
  error?: boolean
}
type Identity = { folderId: string; relPath: string[]; kind: 'file' | 'folder' }
export type CanvasNode = { key: string; entry?: Identity }
export function fileNode(folderId: string, relPath: string[], kind: Identity['kind']): CanvasNode {
  return { key: folderId + '::' + relPath.join('/'), entry: { folderId, relPath, kind } }
}

// 旧路径只用于判断显示权限，不能推断成稳定端点。
export function endpointRoot(meta: HubProjectCanvasMeta, key: string, target?: CanvasEndpoint) {
  if (target) return target.folderId
  if (key.startsWith('card:')) {
    const card = meta.freeCards.find(card => card.id === key.slice(5))
    return card?.reference?.folderId ?? card?.refFolderId ?? undefined
  }
  return key.includes('::') ? key.split('::')[0] : undefined
}

// 旧版将两端名称直接写入 label。只在两侧均为旧路径且能还原原自动名称时剥离，
// 不把系统文件名交给输入框或新关系，原始快照仍供撤销使用。
function editableLabel(project: HubProject, original: HubCanvasLink | undefined, value: string) {
  if (!original || original.fromTarget || original.toTarget) return value
  const leaf = (key: string) => {
    const separator = key.indexOf('::')
    if (separator < 1) return undefined
    const path = key.slice(separator + 2)
    return path ? path.split('/').at(-1) : project.folders.find(f => f.id === key.slice(0, separator))?.name
  }
  const from = leaf(original.fromKey)
  const to = leaf(original.toKey)
  if (!from || !to) return value
  const automatic = from + ' ↔ ' + to
  return original.label.includes(automatic) ? value.replaceAll(automatic, '') : value
}

export function useCanvasRelations(
  session: string, spaceId: string, project: HubProject, meta: HubProjectCanvasMeta, revision: number, disabled: boolean,
  commit: (meta: HubProjectCanvasMeta, revision: number) => Promise<boolean>, invalidate: (id: string, code: string) => void,
) {
  const projectId = project.id
  const [draft, setDraft] = useState<Draft>()
  const tickets = useRef(new Map<Side, { folderId?: string }>())
  useLayoutEffect(() => () => tickets.current.clear(), [])
  const cancel = () => { tickets.current.clear(); setDraft(undefined) }
  const discardRoot = (id: string) => {
    for (const [side, ticket] of tickets.current) if (ticket.folderId === id) tickets.current.delete(side)
    setDraft(old => {
      if (!old) return old
      const from = old.from?.folderId === id ? undefined : old.from
      const to = old.to?.folderId === id ? undefined : old.to
      if (from === old.from && to === old.to) return old
      return {
        ...old, from, to, picking: !from ? 'from' : !to ? 'to' : old.picking,
        error: !from || !to,
      }
    })
  }
  const choose = (node: CanvasNode, side = draft?.picking, expected = draft?.revision) => {
    if (!side || disabled || expected === undefined) return
    const { entry, key } = node
    const ticket = { folderId: entry?.folderId ?? endpointRoot(meta, key) }
    tickets.current.set(side, ticket)
    const selection: Choice = { key, pending: !!entry, folderId: ticket.folderId }
    setDraft(old => old && { ...old, [side]: selection, error: false, picking: side === 'from' && !old.to ? 'to' : undefined })
    if (!entry) return
    const { folderId, kind, relPath } = entry
    void hubTargetResolve(session, { spaceId, projectId, folderId, kind, expectedRevision: expected, selector: { by: 'entry', relPath } })
      .then(({ stableId, catalogRevision }) => {
        if (tickets.current.get(side) !== ticket) return
        const target = { spaceId, projectId, folderId, kind, stableId, catalogRevision }
        setDraft(old => old?.[side] === selection ? { ...old, [side]: { key: 'target:' + stableId, displayKey: 'entry:' + key, folderId, target } } : old)
      })
      .catch(err => {
        if (tickets.current.get(side) !== ticket) return
        setDraft(old => old?.[side] === selection ? { ...old, [side]: undefined, picking: side, error: true } : old)
        const code = String(errorCode(err))
        if (['STALE_REVISION', 'STALE_SESSION', 'ACCESS_DENIED', 'UNBOUND', 'VOLUME_OFFLINE', 'IDENTITY_CHANGED'].includes(code)) {
          invalidate(folderId, code)
        }
      })
  }
  const start = (node?: CanvasNode) => {
    if (disabled) return
    tickets.current.clear()
    setDraft({ revision, picking: 'from', link: {
      id: crypto.randomUUID(), label: '', direction: 'forward', shape: 'curve',
      width: 2, dashed: true, color: '#5474c8', fromPort: 'auto', toPort: 'auto', hidden: false,
    } })
    if (node) choose(node, 'from', revision)
  }
  const edit = (link: HubCanvasLink) => {
    tickets.current.clear()
    const { fromKey, fromTarget, toKey, toTarget, ...style } = link
    const from = { key: fromKey, target: fromTarget, folderId: endpointRoot(meta, fromKey, fromTarget) }
    const to = { key: toKey, target: toTarget, folderId: endpointRoot(meta, toKey, toTarget) }
    setDraft({ link: { ...style, label: editableLabel(project, link, style.label) }, revision, from, to })
  }
  const original = meta.links.find(item => item.id === draft?.link.id)
  const existing = !!original
  const updateLabel = (value: string) => {
    const label = editableLabel(project, original, value)
    setDraft(prev => prev && { ...prev, link: { ...prev.link, label } })
  }
  const submit = async (remove = false) => {
    if (!draft || disabled) return
    const { from, to, link } = draft
    if (!remove && (!from || !to || from.pending || to.pending || from.key === to.key || draft.picking)) return
    const next = { ...link, label: link.label.trim(), fromKey: from?.key ?? '', toKey: to?.key ?? '',
      fromTarget: from?.target, toTarget: to?.target }
    const links = remove ? meta.links.filter(item => item.id !== link.id) :
      existing ? meta.links.map(item => item.id === link.id ? next : item) : [...meta.links, next]
    if (await commit({ ...meta, links }, draft.revision)) cancel()
  }
  return { draft, setDraft, updateLabel, cancel, choose, start, edit, submit, discardRoot, existing }
}

type Actions = ReturnType<typeof useCanvasRelations>
const ports: [CanvasPort, string, string][] = [
  ['auto', '自动', 'Auto'], ['top', '上', 'Top'], ['right', '右', 'Right'], ['bottom', '下', 'Bottom'], ['left', '左', 'Left'],
]
export function RelationEditor({ actions, zh, disabled, names }: {
  actions: Actions; zh: boolean; disabled: boolean; names: Map<string, string>
}) {
  const { draft, setDraft, existing } = actions
  if (!draft) return null
  const { link, from, to, picking } = draft
  const patch = (changes: Partial<Draft['link']>) => setDraft(prev => prev && {
    ...prev, link: { ...prev.link, ...changes },
  })
  const same = !!from && !!to && from.key === to.key
  const legacy = (choice?: Choice) => choice?.key.includes('::') && !choice.pending
  return (
    <form className="hub-linked-bar hub-relation-form" aria-label={zh ? '编辑关系' : 'Edit relation'}
      onSubmit={e => { e.preventDefault(); void actions.submit() }}>
      {(['from', 'to'] as const).map(side => {
        const item = draft[side]
        const title = side === 'from' ? (zh ? '起点' : 'Start') : (zh ? '终点' : 'End')
        const name = item && (names.get(item.key) || (item.displayKey && names.get(item.displayKey)) || (legacy(item) ? (zh ? '旧端点' : 'Legacy') : (zh ? '未定位' : 'Unavailable')))
        const port = side === 'from' ? 'fromPort' : 'toPort'
        return (
          <div key={side} className="hub-endpoint">
            <button type="button" className="hub-btn hub-btn--sm" disabled={disabled} title={name || title}
              aria-pressed={picking === side} aria-label={(zh ? '改接' : 'Change ') + title}
              onClick={() => setDraft({ ...draft, picking: side, error: false })}>
              {picking === side ? (zh ? '点选' : 'Pick ') + title : title}
              {name && <span>{name}</span>}
            </button>
            <select className="hub-select hub-select--sm" aria-label={title + (zh ? '位置' : ' port')} disabled={disabled}
              value={link[port] ?? 'auto'} onChange={e => patch({ [port]: e.target.value })}>
              {ports.map(([value, cn, en]) => <option key={value} value={value}>{zh ? cn : en}</option>)}
            </select>
          </div>
        )
      })}
      <input className="hub-input" maxLength={256} disabled={disabled} value={link.label} aria-label={zh ? '关系说明' : 'Relation label'}
        placeholder={zh ? '关系说明' : 'Relation label'} onChange={e => actions.updateLabel(e.target.value)} />
      <select className="hub-select hub-select--sm" aria-label={zh ? '方向' : 'Direction'} disabled={disabled}
        value={link.direction ?? 'forward'} onChange={e => patch({ direction: e.target.value as HubCanvasLink['direction'] })}>
        <option value="none">{zh ? '无向' : 'None'}</option>
        <option value="forward">{zh ? '单向' : 'Forward'}</option>
        <option value="both">{zh ? '双向' : 'Both'}</option>
      </select>
      <select className="hub-select hub-select--sm" aria-label={zh ? '线型' : 'Shape'} disabled={disabled}
        value={link.shape ?? 'curve'} onChange={e => patch({ shape: e.target.value as HubCanvasLink['shape'] })}>
        <option value="straight">{zh ? '直线' : 'Straight'}</option>
        <option value="curve">{zh ? '曲线' : 'Curve'}</option>
        <option value="elbow">{zh ? '折线' : 'Elbow'}</option>
      </select>
      <input type="color" aria-label={zh ? '颜色' : 'Color'} disabled={disabled}
        value={link.color ?? '#5474c8'} onChange={e => patch({ color: e.target.value })} />
      <select className="hub-select hub-select--sm" aria-label={zh ? '粗细' : 'Width'} disabled={disabled}
        value={link.width ?? 2} onChange={e => patch({ width: Number(e.target.value) })}>
        {Array.from({ length: 8 }, (_, i) => <option key={i} value={i + 1}>{i + 1} px</option>)}
      </select>
      <label><input type="checkbox" disabled={disabled} checked={link.dashed ?? true}
        onChange={e => patch({ dashed: e.target.checked })} />{zh ? '虚线' : 'Dashed'}</label>
      <label><input type="checkbox" disabled={disabled} checked={link.hidden ?? false}
        onChange={e => patch({ hidden: e.target.checked })} />{zh ? '隐藏关系' : 'Hidden'}</label>
      {(draft.error || same) && <span role="alert">{zh ? '请重新选择不同的节点' : 'Select distinct, available nodes'}</span>}
      {!disabled && <button type="submit" className="hub-btn hub-btn--sm hub-btn--primary"
        disabled={!from || !to || from.pending || to.pending || !!picking || same}>{zh ? '保存关系' : 'Save relation'}</button>}
      {existing && !disabled && <button type="button" className="hub-btn hub-btn--sm" onClick={() => void actions.submit(true)}>
        {zh ? '删除关系' : 'Remove relation'}
      </button>}
      <button type="button" className="hub-btn hub-btn--sm" onClick={actions.cancel}>{zh ? '关闭' : 'Close'}</button>
    </form>
  )
}

export function RelationList({ actions, zh, links, names }: {
  actions: Actions; zh: boolean; links: HubCanvasLink[]; names: Map<string, string>
}) {
  if (!links.length) return null
  return (
    <div className="hub-pcanvas-links-bar" aria-label={zh ? '自定义关系' : 'Relations'}>
      {links.map((link, i) => {
        const label = link.label || (zh ? '关系 ' : 'Relation ') + (i + 1)
        const missing = !names.has(link.fromKey) || !names.has(link.toKey)
        return <button key={link.id} className="hub-btn hub-btn--sm" type="button" aria-pressed={actions.draft?.link.id === link.id}
          aria-label={(zh ? '编辑关系 ' : 'Edit relation ') + label} title={label} onClick={() => actions.edit(link)}>
          {link.hidden ? <EyeOff size={13} /> : <Link2 size={13} />}
          <span>{label}</span>
          {missing && <small>{zh ? '未定位' : 'Unresolved'}</small>}
        </button>
      })}
    </div>
  )
}

export function CanvasTools({ actions, history, zh, disabled }: {
  actions: Actions; history: { canUndo: boolean; canRedo: boolean; restore: (mode: 'undo' | 'redo') => Promise<void> }
  zh: boolean; disabled: boolean
}) {
  return <>
    <button type="button" className="hub-icon-btn" disabled={disabled || !!actions.draft}
      title={zh ? '新建关系' : 'New relation'} onClick={() => actions.start()}><Link2 size={15} /></button>
    <button type="button" className="hub-icon-btn" disabled={disabled || !history.canUndo || !!actions.draft}
      title={zh ? '撤销画布操作' : 'Undo canvas change'} onClick={() => void history.restore('undo')}><Undo2 size={15} /></button>
    <button type="button" className="hub-icon-btn" disabled={disabled || !history.canRedo || !!actions.draft}
      title={zh ? '重做画布操作' : 'Redo canvas change'} onClick={() => void history.restore('redo')}><Redo2 size={15} /></button>
  </>
}
