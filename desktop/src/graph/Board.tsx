import { useId, useMemo, type RefObject } from 'react'
import {
  AudioLines, BookOpen, BriefcaseBusiness, Clapperboard, ClipboardList, File, Files, FileText,
  Folder, FolderSearch, FolderSymlink, Image, Layers3, Link2, Network, ScanLine, SquareDashed, StickyNote, Tag,
} from 'lucide-react'
import type { Drawing, GraphEdge, GraphNode } from '../bridge/graph'
import { CanvasSurface, type CanvasAction } from '../canvas/Surface'
import type { CanvasItem } from '../canvas/layout'
import { basicSearch, type CanvasSource, type GroupMode } from '../canvas/projection'
import { GraphNodeIcon, GraphNodeMedia, GraphNodeTag, nodeAppearance, resolveNodeStyles } from './Appearance'
import { GraphEdges } from './GraphEdges'
import { nodeName, type GraphCopy } from './copy'

const icons = {
  project: BriefcaseBusiness, folder: Folder, file: File, fileReference: Link2, folderReference: FolderSymlink,
  versionGroup: Layers3, topic: Tag, text: FileText, note: StickyNote, image: Image, video: Clapperboard,
  audio: AudioLines, webLink: Link2, todo: ClipboardList, knowledge: BookOpen, library: Files, excerpt: ScanLine,
  canvasReference: Network, group: SquareDashed,
}
const rootsKey = ':roots'

export function GraphBoard({ drawing, pending, blocked, selected, selectedButton, t, onSelect, onAction, storageKey, reveal,
  focusedEdge, onDismissPreview, language = 'zh' }: {
  drawing: Drawing | undefined; pending: boolean; blocked: boolean; selected: string | undefined; t: GraphCopy
  selectedButton: RefObject<HTMLButtonElement | null>
  onSelect: (node: GraphNode) => void
  onAction?: (action: CanvasAction, id?: string) => void
  language?: 'zh' | 'en'
  storageKey?: string
  reveal?: { id: string; relatedId?: string }
  focusedEdge?: string
  onDismissPreview?: () => boolean
}) {
  const marker = useId()
  const styles = useMemo(() => resolveNodeStyles(drawing), [drawing])
  const data = useMemo(() => {
    const nodes = new Map(drawing?.nodes.map(node => [node.id, node]))
    const edges = new Map<string, GraphEdge[]>()
    const parents = new Map<string, string>()
    const children = new Map<string, string[]>()
    const versionGroups = new Map<string, Set<string>>()
    const groupings = new Set<GroupMode>(['none', 'type'])

    function addVersion(id: string, groupId: string) {
      const group = nodes.get(groupId)
      const item = nodes.get(id)
      if (group?.kind !== 'versionGroup' || group.state !== 'ready' || item?.state !== 'ready') return
      const assigned = versionGroups.get(id) ?? new Set()
      assigned.add(nodeName(group, t))
      versionGroups.set(id, assigned)
      groupings.add('version')
    }

    for (const edge of drawing?.edges ?? []) {
      if (!nodes.has(edge.from) || !nodes.has(edge.to)) continue
      for (const id of [edge.from, edge.to]) {
        const list = edges.get(id)
        if (list) list.push(edge)
        else edges.set(id, [edge])
      }
      if (edge.kind !== 'custom') {
        addVersion(edge.from, edge.to)
        addVersion(edge.to, edge.from)
      }
      if (edge.kind !== 'hierarchy' || parents.has(edge.to)) continue
      parents.set(edge.to, edge.from)
    }
    // 历史图中即使有环，也保留每个节点的定位和搜索入口。
    const checked = new Set<string>()
    for (const id of nodes.keys()) {
      const track = new Set<string>()
      let next: string | undefined = id
      while (next !== undefined && !checked.has(next)) {
        if (track.has(next)) { parents.delete(next); break }
        track.add(next)
        next = parents.get(next)
      }
      for (const member of track) checked.add(member)
    }

    const items = new Map<string, CanvasItem>()
    for (const [id, node] of nodes) {
      if (node.state === 'ready' && node.style?.tag) groupings.add('tag')
      const parent = parents.get(id)
      const owner = parent ?? rootsKey
      const siblings = children.get(owner)
      if (siblings) siblings.push(id)
      else children.set(owner, [id])
      const style = styles.get(id)
      const titleHeight = Math.max(20, Math.ceil((style?.fontSize ?? 13) * 1.2))
      const height = Math.max(52, titleHeight + (style?.tag ? 36 : 18) + 12)
      items.set(id, { id, parent, w: style?.width ?? 200, h: height, label: nodeName(node, t) })
    }

    const source: CanvasSource = {
      get: id => items.get(id),
      children: id => children.get(id ?? rootsKey) ?? [],
      group: (id, mode) => {
        const node = nodes.get(id)
        if (mode === 'type') return node ? t[node.kind] : undefined
        if (mode === 'tag') return node?.state === 'ready' ? node.style?.tag : undefined
        const versions = versionGroups.get(id)
        if (mode === 'version' && versions) return [...versions].sort().join(' · ')
      },
      search: (query, scope) => basicSearch(items.values(), query, scope ? id => {
        let cursor: string | undefined = id
        while (cursor !== undefined && cursor !== scope) cursor = parents.get(cursor)
        return cursor === scope
      } : undefined),
    }
    return { nodes, edges, groupings, source }
  }, [drawing, styles, t])

  return <div className="fw-graph-board" aria-busy={pending}
    role={data.nodes.size ? undefined : 'region'} aria-label={data.nodes.size ? undefined : t.canvas} tabIndex={data.nodes.size ? undefined : 0}>
    {pending && !drawing && <p className="fw-graph-empty" role="status">{t.loading}</p>}
    {drawing && data.nodes.size === 0 && <p className="fw-graph-empty" role="status">{t.empty}</p>}
    {data.nodes.size > 0 && <CanvasSurface label={t.canvas} language={language} storageKey={storageKey && 'graph:' + storageKey}
      reveal={reveal} onDismissPreview={onDismissPreview} defaultMode="tree" source={data.source} selected={selected} blocked={blocked} groupings={data.groupings} onAction={onAction}
      select={id => { const node = data.nodes.get(id); if (node) onSelect(node) }}
      activeRef={(element, id) => { if (id === selected) selectedButton.current = element }}
      renderEdges={(positions, _, visible, chosen) => {
        const edges = new Set<GraphEdge>()
        for (const id of visible) {
          for (const edge of data.edges.get(id) ?? []) edges.add(edge)
        }
        return <GraphEdges edges={[...edges]} positions={positions} selected={chosen} nodes={data.nodes} focusedEdge={focusedEdge}/>
      }}
      renderItem={(item, box, button) => {
        const node = data.nodes.get(item.id)!
        const smart = node.state === 'ready' && !!node.smartId
        const Icon = smart ? FolderSearch : icons[node.kind]
        const appearance = styles.get(node.id)
        const status = `${marker}-${item.id}`
        return <button {...button} className="fw-graph-node" data-state={node.state}
          style={{ ...nodeAppearance(appearance), left: box.x, top: box.y, width: box.w, height: box.h }}
          aria-label={item.label} aria-describedby={status} title={item.label}>
          <GraphNodeIcon node={node} style={appearance} fallback={<Icon aria-hidden="true"/>}/>
          <span>
            <bdi>{item.label}</bdi>
            <small id={status}>{smart ? t.smartNode : node.state === 'ready' ? t[node.kind] : t[node.state]}</small>
            <GraphNodeTag node={node} style={appearance}/>
          </span>
          <GraphNodeMedia node={node} style={appearance}/>
        </button>
      }}/>}
  </div>
}
