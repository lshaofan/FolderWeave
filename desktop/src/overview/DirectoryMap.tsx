import { useCallback, useMemo, type CSSProperties } from 'react'
import { ChevronDown, ChevronRight, File, FolderClosed, FolderOpen } from 'lucide-react'
import { CanvasSurface } from '../canvas/Surface'
import type { Box, CanvasItem } from '../canvas/layout'
import { type CanvasSource, type GroupMode } from '../canvas/projection'
import { dateOf, extension, rootId, type Directory } from './directory'
import type { Copy, Language } from './copy'
import { EntryLabel } from './EntryLabel'

type Groups = { tags?: ReadonlyMap<string, readonly string[]>; versions?: ReadonlyMap<string, readonly string[]> }
type Props = {
  reveal?:{id:string}
  onMove?:(id:string)=>void
  onPreview?:(id:string)=>void
  dismiss?:()=>boolean
  graph: Directory; root: string; t: Copy; selected: string; focus: string
  expanded: Set<string>; select: (id: string) => void; toggle: (id: string) => void; focusFolder: (id: string) => void
  language?: Language; storageKey?: string; groups?: Groups
}

function branchIndex(value: string) {
  let hash = 0
  for (const char of value) hash = (Math.imul(hash, 31) + char.charCodeAt(0)) >>> 0
  return hash % 5
}

function connector(from: Box, to: Box) {
  const ax = from.x + from.w / 2, ay = from.y + from.h / 2
  const bx = to.x + to.w / 2, by = to.y + to.h / 2
  if (Math.abs(bx - ax) >= Math.abs(by - ay) * .33 && Math.abs(bx - ax) >= (from.w + to.w) / 2) {
    const x = bx > ax ? from.x + from.w : from.x
    const end = bx > ax ? to.x : to.x + to.w
    const mid = (x + end) / 2
    return `M ${x} ${ay} C ${mid} ${ay} ${mid} ${by} ${end} ${by}`
  }
  const y = by > ay ? from.y + from.h : from.y
  const end = by > ay ? to.y : to.y + to.h
  const mid = (y + end) / 2
  return `M ${ax} ${y} C ${ax} ${mid} ${bx} ${mid} ${bx} ${end}`
}

export function DirectoryMap({
  reveal, onMove, onPreview, dismiss, graph, root, t, selected, focus, expanded, select, toggle, focusFolder, language = 'zh', storageKey, groups,
}: Props) {
  const groupings = useMemo(() => {
    const available = new Set<GroupMode>(['none', 'type', 'date'])
    if (groups?.tags?.size) available.add('tag')
    if (groups?.versions?.size) available.add('version')
    return available
  }, [groups])
  const isExpanded = useCallback((id: string) => expanded.has(id), [expanded])
  const source = useMemo<CanvasSource>(() => {
    const childIds = new Map<string, readonly string[]>()
    const calendar = new Intl.DateTimeFormat(language, { year: 'numeric', month: 'long', timeZone: 'UTC' })
    const months = new Map<number, string>()
    const get = (id: string): CanvasItem | undefined => {
      if (id === rootId) return { id, label: root, w: 224, h: 36 }
      const entry = graph.byId.get(id)
      if (!entry) return undefined
      return { id, label: entry.name, parent: entry.parent, w: id === focus ? 224 : 208, h: 36, date: dateOf(entry)?.getTime() }
    }
    const contains = (id: string, ancestor: string) => {
      let cursor = graph.byId.get(id)
      while (cursor && cursor.id !== ancestor) {
        cursor = graph.byId.get(cursor.parent)
      }
      return cursor?.id === ancestor
    }
    return {
      get,
      children: id => {
        if (id === undefined) return [rootId]
        const known = childIds.get(id)
        if (known) return known
        const ids = (graph.children.get(id) ?? []).map(entry => entry.id)
        childIds.set(id, ids)
        return ids
      },
      group: (id, mode) => {
        const entry = graph.byId.get(id)
        if (!entry) return
        if (mode === 'type') return entry.kind === 'folder' ? t.folder : extension(entry.name) || t.file
        if (mode === 'date') {
          const date = dateOf(entry)
          if (!date) return
          const key = date.getUTCFullYear() * 12 + date.getUTCMonth()
          const cached = months.get(key)
          if (cached) return cached
          const title = calendar.format(date)
          months.set(key, title)
          return title
        }
        const names = (mode === 'tag' ? groups?.tags : groups?.versions)?.get(id)
        return names?.length ? [...new Set(names)].sort().join(' · ') : undefined
      },
      search: (query, scope) => {
        const needle = query.trim().toLocaleLowerCase()
        if (!needle) return []
        const matches: CanvasItem[] = []
        const entireRoot = !scope || scope === rootId
        if (entireRoot && root.toLocaleLowerCase().includes(needle)) matches.push(get(rootId)!)
        for (const entry of graph.ordered) {
          if (entry.name.toLocaleLowerCase().includes(needle) && (entireRoot || contains(entry.id, scope))) {
            matches.push(get(entry.id)!)
            if (matches.length >= 50) break
          }
        }
        return matches
      },
    }
  }, [graph, root, focus, language, groups, t])

  const branches = useMemo(() => {
    const result = new Map<string, number>()
    return (id: string) => {
      if (result.has(id)) return result.get(id)!
      const trail: string[] = []
      let current = graph.byId.get(id)
      while (current && current.parent !== focus && !result.has(current.id)) {
        trail.push(current.id)
        current = graph.byId.get(current.parent)
      }
      const color = current ? result.get(current.id) ?? branchIndex(current.id) : branchIndex(id)
      for (const child of trail) result.set(child, color)
      result.set(id, color)
      return color
    }
  }, [graph, focus])

  return <section className="ov-map">
    <CanvasSurface label={t.mapRegion} defaultMode="tree" root={focus} storageKey={storageKey && 'directory:' + storageKey}
      {...{ language, source, selected, select, groupings, toggle }} expanded={isExpanded}
      reveal={reveal} onDismissPreview={dismiss}
      onPreview={onPreview} onMove={onMove}
      onFocus={id => {
        const entry = graph.byId.get(id)
        if (id === focus || entry?.kind !== 'folder' || entry.state !== 'present') return false
        focusFolder(id)
        return true
      }}
      onExit={focus === rootId ? undefined : () => { focusFolder(graph.byId.get(focus)?.parent ?? rootId); return true }}
      renderEdges={(positions, items, visible) => <svg className="ov-edges" aria-hidden="true">
        {items.map(node => {
          if (!node.parent || !visible.has(node.id) || !visible.has(node.parent)) return null
          return <path key={node.id} data-edge="" data-branch={branches(node.id)}
            d={connector(positions.get(node.parent)!, positions.get(node.id)!)}/>
        })}
      </svg>}
      renderItem={(item, box, button, open, toggleBranch) => {
        const entry = graph.byId.get(item.id)
        const name = item.label
        const Icon = entry?.kind === 'file' ? File : open ? FolderOpen : FolderClosed
        const hasChildren = !!graph.children.get(item.id)?.length
        return <div className="ov-map-group" data-root={item.id === focus} data-branch={branches(item.id)}
          style={{ '--node-x': box.x + 'px', '--node-y': box.y + 'px', width: box.w } as CSSProperties}>
          <button {...button} className="ov-map-node" title={entry?.path.join(' / ') ?? name}
            aria-label={entry && entry.state !== 'present' ? `${name} · ${t[entry.state]}` : name}
            data-state={entry?.state}
            onDoubleClick={() => { if (entry?.kind === 'folder' && entry.state === 'present') focusFolder(item.id) }}>
            <Icon aria-hidden="true"/><EntryLabel name={name} file={entry?.kind === 'file'}/>
          </button>
          {hasChildren && item.id !== focus && <button type="button" className="ov-branch-toggle"
            aria-expanded={open} tabIndex={selected === item.id ? 0 : -1} aria-label={(open ? t.collapse : t.expand) + ' ' + name}
            onClick={toggleBranch}>{open ? <ChevronDown/> : <ChevronRight/>}</button>}
        </div>
      }}/>
  </section>
}
