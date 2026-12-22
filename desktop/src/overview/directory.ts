import type { Entry } from '../bridge/catalog'
import type { Language } from './copy'

export const rootId = ':root'
export type DirectoryEntry = Entry & { name: string; parent: string }
export type Directory = {
  ordered: DirectoryEntry[]
  byId: Map<string, DirectoryEntry>
  children: Map<string, DirectoryEntry[]>
}

export function buildDirectory(records: readonly Entry[], language: Language, showHidden = false): Directory {
  const deduped = new Map<string, Entry>()
  for (const record of records) {
    if (record.path.length === 0) continue
    if (!showHidden && record.path.some(seg => seg.startsWith('.'))) continue
    const key = `${record.kind}:${JSON.stringify(record.path)}`
    const existing = deduped.get(key)
    if (!existing || (existing.state !== 'present' && record.state === 'present')) {
      deduped.set(key, record)
    }
  }
  const uniqueRecords = [...deduped.values()]
  const folders = new Map<string, string>()
  for (const record of uniqueRecords) {
    if (record.kind === 'folder' && record.state === 'present') folders.set(JSON.stringify(record.path), record.id)
  }
  const ordered = uniqueRecords.map(record => ({
    ...record,
    name: record.path.at(-1)!,
    parent: folders.get(JSON.stringify(record.path.slice(0, -1))) ?? rootId,
  }))
  const names = new Intl.Collator(language, { numeric: true })
  ordered.sort((a, b) => {
    const kind = Number(a.kind === 'file') - Number(b.kind === 'file')
    return kind || names.compare(a.name, b.name) || a.id.localeCompare(b.id)
  })
  const byId = new Map<string, DirectoryEntry>()
  const children = new Map<string, DirectoryEntry[]>()
  for (const entry of ordered) {
    byId.set(entry.id, entry)
    const siblings = children.get(entry.parent)
    if (siblings) siblings.push(entry)
    else children.set(entry.parent, [entry])
  }
  return { ordered, byId, children }
}

export function ancestorsOf(graph: Directory, folderId: string): DirectoryEntry[] {
  if (folderId === rootId) return []
  const trail: DirectoryEntry[] = []
  let current = graph.byId.get(folderId)
  const visited = new Set<string>()
  while (current && !visited.has(current.id)) {
    visited.add(current.id)
    trail.push(current)
    current = current.parent === rootId ? undefined : graph.byId.get(current.parent)
  }
  trail.reverse()
  return trail
}

export function dateOf(entry: DirectoryEntry) {
  const value = entry.modifiedMs
  return typeof value === 'number' && Number.isFinite(value) && Math.abs(value) <= 8.64e15
    ? new Date(value) : null
}

export function extension(name: string) {
  const index = name.lastIndexOf('.')
  return index > 0 && index < name.length - 1 ? name.slice(index + 1).toLocaleUpperCase('en') : ''
}
