import { useMemo, useState, type CSSProperties } from 'react'
import { ArrowRight, StickyNote } from 'lucide-react'
import type { HubProject, HubProjectCanvasMeta } from '../bridge/hub'
import type { FolderListing } from '../bridge/hubFolderPage'
import type { ReferenceSource } from './projectContextMenus'
import './branchColors.css'

type Meta = HubProjectCanvasMeta
export type ColorChange = { kind: 'color'; items: ReferenceSource[]; color: string | null }
export const branchPalette = [
  { id: 'blue', zh: '蓝', en: 'Blue', ink: 'var(--blue)' },
  { id: 'green', zh: '绿', en: 'Green', ink: 'var(--success)' },
  { id: 'amber', zh: '琥珀', en: 'Amber', ink: 'var(--ochre)' },
  { id: 'orange', zh: '橙', en: 'Orange', ink: 'var(--warning)' },
  { id: 'red', zh: '红', en: 'Red', ink: 'var(--danger)' },
  { id: 'pink', zh: '粉', en: 'Pink', ink: 'var(--rose)' },
  { id: 'purple', zh: '紫', en: 'Purple', ink: 'var(--purple)' },
  { id: 'indigo', zh: '靛蓝', en: 'Indigo', ink: 'var(--accent)' },
  { id: 'cyan', zh: '青', en: 'Teal', ink: 'var(--green)' },
  { id: 'gray', zh: '灰', en: 'Gray', ink: 'var(--muted)' },
]
const colors = new Map(branchPalette.map(spec => [spec.id, spec]))
const automatic = ['blue', 'cyan', 'purple', 'amber', 'pink']
const node = (id: string, path: string[]) => id + '::' + path.join('/')

// 自动色仅由一级分支 ID 决定。实际保存的只有用户设置的覆盖，移动视口、分页和重新排序均不改色。
function effective(meta: Meta, id: string, path: string[]) {
  for (let depth = path.length; depth >= 0; depth--) {
    const choice = meta.nodeStyles[node(id, path.slice(0, depth))]?.color
    const spec = choice && colors.get(choice)
    if (spec) return spec
  }
  let hash = 0
  for (const char of id) hash = (Math.imul(hash, 31) + char.codePointAt(0)!) >>> 0
  return colors.get(automatic[hash % automatic.length]!)!
}

export function branchAttrs(meta: Meta, id: string, path: string[]) {
  const spec = effective(meta, id, path)
  return { 'data-branch-color': spec.id, style: { '--hub-branch': spec.ink } as CSSProperties }
}

function scopeCounts(change: ColorChange, meta: Meta, listings: Record<string, FolderListing>, showHidden: boolean) {
  const hiddenExts = new Set(showHidden ? [] : meta.hiddenExts.map(ext => ext.toLowerCase()))
  const targets = new Set(change.items.map(item => node(item.folderId, item.relPath)))
  const roots = new Set(change.items.filter(item => item.kind === 'folder').map(item => item.folderId))
  let inherited = 0
  let protectedCount = 0
  for (const { folderId, entries, page } of Object.values(listings)) {
    if (!roots.has(folderId)) continue
    for (const entry of entries) {
      const path = entry.relPath
      if (!page && entry.kind === 'file' && entry.ext && hiddenExts.has(entry.ext.toLowerCase())) continue
      if (targets.has(node(folderId, path))) continue
      let inherits: boolean | undefined
      for (let i = 0; i <= path.length; i++) {
        const key = node(folderId, path.slice(0, i))
        const style = meta.nodeStyles[key]
        if (!showHidden && style?.hidden) { inherits = undefined; break }
        if (targets.has(key)) inherits = true
        else if (inherits && style?.color && colors.has(style.color)) inherits = false
      }
      if (inherits === true) inherited++
      if (inherits === false) protectedCount++
    }
  }
  return { inherited, protectedCount }
}

export function BranchPreview({ panel, change, verified, project, before, after, listings, showHidden, zh, busy, apply, close }: {
  panel: React.RefObject<HTMLDivElement | null>
  verified: boolean; change: ColorChange; project: HubProject; before: Meta; after: Meta; listings: Record<string, FolderListing>
  showHidden: boolean; zh: boolean; busy: boolean; apply: () => Promise<boolean>; close: () => void
}) {
  const [failed, setFailed] = useState(false)
  const [applying, setApplying] = useState(false)
  const counts = useMemo(() => scopeCounts(change, before, listings, showHidden), [change, before, listings, showHidden])
  const roots = new Map(project.folders.filter(f => f.status === 'available').map(f => [f.id, f.name]))
  if (change.items.some(item => !roots.has(item.folderId))) return null
  const swatch = (meta: Meta, item: ReferenceSource) => {
    const spec = effective(meta, item.folderId, item.relPath)
    return <span className="hub-branch-swatch"><i style={{ background: spec.ink }} />{zh ? spec.zh : spec.en}</span>
  }
  const folders = change.items.some(item => item.kind === 'folder')
  const title = zh ? '配色预览' : 'Color preview'
  return <div className="hub-modal-backdrop hub-branch-backdrop" onMouseDown={e => {
    if (e.target === e.currentTarget && !busy) close()
  }}>
    <div className="hub-modal hub-branch-dialog" ref={panel} tabIndex={-1} role="dialog" aria-modal="true" aria-label={title}
      onKeyDown={e => { if (e.key === 'Escape' && !e.nativeEvent.isComposing && e.keyCode !== 229 && !busy) { e.stopPropagation(); close() } }}>
      <div className="hub-modal-header"><strong>{title}</strong>
        <span>{zh ? `已选 ${change.items.length} 项` : `${change.items.length} selected`}</span>
      </div>
      <div className="hub-modal-body">
        <ul>{change.items.map(item => {
          const label = [roots.get(item.folderId), ...item.relPath].join(' / ')
          return <li key={node(item.folderId, item.relPath)}>
            <span title={label}>{label}</span>
            {swatch(before, item)}<ArrowRight aria-hidden size={14} />{swatch(after, item)}
          </li>
        })}</ul>
        {folders && <p>{zh ? '下级继承此颜色，独立配色的分支保持不变。' : 'Descendants inherit the color. Custom branches keep their colors.'}</p>}
        {folders && <small>{zh
          ? `已载入下级中，${counts.inherited} 项继承，${counts.protectedCount} 项保留原色`
          : `Loaded descendants · Inherited ${counts.inherited} · Unchanged ${counts.protectedCount}`}</small>}
        {!change.color && <p>{zh ? '移除所选节点的独立配色，恢复上级或自动颜色。' : 'Remove selected overrides and use inherited or automatic colors.'}</p>}
        {!verified && <small role="status">{zh ? '正在核实原件…' : 'Verifying originals…'}</small>}
        {failed && <span role="alert">{zh ? '配色未保存' : 'Colors were not saved'}</span>}
      </div>
      <div className="hub-modal-footer">
        <button type="button" className="hub-btn" disabled={busy} autoFocus onClick={close}>{zh ? '取消' : 'Cancel'}</button>
        <button type="button" className="hub-btn hub-btn--primary" disabled={busy || applying || !verified}
          onClick={async () => {
            setApplying(true)
            try { if (await apply()) close(); else setFailed(true) }
            finally { setApplying(false) }
          }}>{zh ? '应用颜色' : 'Apply color'}</button>
      </div>
    </div>
  </div>
}

export function NoteMarker({ name, note, zh, edit }: { name: string; note: string; zh: boolean; edit?: (trigger: HTMLElement) => void }) {
  if (!note) return null
  if (!edit) return <span className="hub-node-note" role="img" title={note} aria-label={(zh ? '备注 · ' : 'Note · ') + note}>
    <StickyNote aria-hidden size={14} />
  </span>
  return <button type="button" className="hub-icon-btn hub-node-note" title={note}
    aria-label={(zh ? '编辑备注 · ' : 'Edit note · ') + name} onClick={e => { e.stopPropagation(); edit(e.currentTarget) }}>
    <StickyNote aria-hidden size={15} />
  </button>
}
