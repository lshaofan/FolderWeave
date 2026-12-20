import { invoke } from '@tauri-apps/api/core'
import type { FolderPage } from './folder'

export const nodeKinds = [
  'project', 'folder', 'file', 'fileReference', 'folderReference', 'versionGroup', 'topic', 'text', 'note',
  'image', 'video', 'audio', 'webLink', 'todo', 'knowledge', 'library', 'excerpt', 'canvasReference', 'group',
] as const
export const edgeKinds = ['hierarchy', 'reference', 'custom'] as const

export type NodeKind = typeof nodeKinds[number]
export type EdgeKind = typeof edgeKinds[number]
export type TargetKind = 'file' | 'folder' | 'project' | 'canvas'
export type Anchor = 'auto' | 'top' | 'right' | 'bottom' | 'left'
export type EdgeStyle = {
  direction?: 'none' | 'forward' | 'both'
  line?: 'straight' | 'curve' | 'elbow'
  color?: string
  width?: number
  dash?: 'solid' | 'dashed' | 'dotted'
  label?: string
  start?: Anchor
  end?: Anchor
  hidden?: boolean
}
export type NodeStyle = {
  background?: string; border?: string; icon?: string; color?: string
  fontSize?: number; bold?: boolean; width?: number; tag?: string
  cover?: string; thumbnail?: boolean; inherit?: boolean
}
export type ContentFormat = 'text' | 'link' | 'rich' | 'code' | 'png' | 'jpeg'
export type CaptureFormat = ContentFormat | 'file' | 'folder'
export type GraphSource = { tabId: string; recordId: string }
export type GraphNode = { style?: NodeStyle; capture?: { format: ContentFormat; content: string }; id: string; kind: NodeKind;
  label: string | null; state: 'ready' | 'placeholder' | 'unavailable'; smartId?: string; source?: GraphSource }
export type GraphEdge = { style?: EdgeStyle; id: string; kind: EdgeKind; from: string; to: string }
export type Drawing = { version: 1; revision: string; canSave: boolean; nodes: GraphNode[]; edges: GraphEdge[] }
export type Target = { id: string; kind: TargetKind; path: string[] }
export type Location = { tabId: string; path: string[]; canvasId: string | null; page: FolderPage }
export type Edit =
  | { op: 'add'; kind: NodeKind; target?: string; label?: string }
  | { op: 'remove'; id: string }
  | { op: 'connect'; kind: EdgeKind; from: string; to: string }
  | { op: 'disconnect'; id: string }
  | { op: 'branch'; parent?: string; label: string }
  | { op: 'rename'; id: string; label: string }
  | { op: 'capture'; parent?: string; format: CaptureFormat; content: string }
  | { op: 'revise'; id: string; kind: EdgeKind; from: string; to: string; style?: EdgeStyle }
  | { op: 'decorate'; id: string; style?: NodeStyle }
  | { op: 'smart'; id: string; parent?: string }

type Scope = { session: string; cursor: string; canvasId: string }

export async function readGraph(scope: Scope, subscriptionId?: string) {
  return checked(await invoke<Drawing>('graph_current', { version: 1, ...scope, subscriptionId }))
}

export function cancelGraph(session: string, cursor: string, subscriptionId: string) {
  return invoke<void>('graph_cancel', { version: 1, session, cursor, subscriptionId })
}

export async function readGraphTargets(scope: Scope, tabId: string, subscriptionId: string) {
  return checked(await invoke<{ version: 1; targets: Target[] }>('graph_targets', { version: 1, ...scope, tabId, subscriptionId }))
}

export async function applyGraph(scope: Scope, revision: string, generation: string | null, edit: Edit) {
  const reply = await invoke<Drawing | null>('graph_apply', { version: 1, ...scope, revision, generation, edit })
  return reply === null ? null : checked(reply)
}

export async function locateGraphNode(scope: Scope, nodeId: string): Promise<Location> {
  const { tabId, path, canvasId, page } = checked(await invoke<Location & { version: 1 }>('graph_locate', { version: 1, ...scope, nodeId }))
  return { tabId, path, canvasId, page }
}

function checked<T extends { version: 1 }>(value: T) {
  if (value?.version !== 1) throw { code: 'UNSUPPORTED_VERSION' }
  return value
}

export async function readGraphThumbnail(scope: Scope, nodeId:string, revision:string) {
  return checked(await invoke<{version:1;image:string|null}>('graph_thumbnail', {version:1,...scope,nodeId,revision})).image
}
