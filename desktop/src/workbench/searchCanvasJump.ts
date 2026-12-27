import { hubProjectFolderEntries, hubTargetResolve, type HubDirEntry } from '../bridge/hub'
import { hubFolderPage, type FolderListing } from '../bridge/hubFolderPage'
import type { SearchJump } from '../bridge/hubSearch'
import { searchCanvas, type FindSource } from './canvasFindModel'

export function canvasSelection(jump: SearchJump | undefined, source: FindSource) {
  if (!jump || jump.projectId !== source.project.id || jump.revision !== source.state.revision ||
      !['link', 'card', 'topic', 'project'].includes(jump.kind)) return
  const key = (jump.kind === 'link' ? 'relation' : jump.kind) + ':' + jump.id
  return searchCanvas(source, '', new Map(), key)[0]
}

// 逐层补读不发布中间结果。最后一次原件身份及目录修订核验通过后，再把载入的分支交给画布。
export async function searchBranch(session: string, spaceId: string, jump: SearchJump, valid: () => boolean) {
  const { kind, projectId, folderId, relPath, id, revision, catalogRevision } = jump
  if (!projectId || !folderId || !relPath || (kind !== 'file' && kind !== 'folder')) return
  let entry: HubDirEntry | undefined
  const rows: Record<string, FolderListing> = {}
  const scope = { spaceId, projectId, folderId, expectedRevision: revision }
  for (let i = 0; i < relPath.length; i++) {
    const parent = relPath.slice(0, i)
    const name = relPath[i]!
    const reply = await hubFolderPage(session, { ...scope, relPath: parent, includeName: name, groupBy: 'none', showHidden: false },
      () => hubProjectFolderEntries(session, projectId, folderId, parent, false, name))
    if (!valid()) return
    const expected = i === relPath.length - 1 ? kind : 'folder'
    const matches = reply.entries.filter(e => e.name === name && e.kind === expected &&
      JSON.stringify(e.relPath) === JSON.stringify([...parent, name]))
    if (reply.folderId !== folderId || JSON.stringify(reply.relPath) !== JSON.stringify(parent) || matches.length !== 1) {
      throw { code: 'IDENTITY_CHANGED' }
    }
    rows[folderId + '::' + parent.join('/')] = reply
    entry = matches[0]
  }
  const verified = await hubTargetResolve(session, { ...scope, kind, selector: { by: 'record', stableId: id } })
  if (!valid()) return
  if (verified.catalogRevision !== catalogRevision || JSON.stringify(verified.relPath) !== JSON.stringify(relPath)) {
    throw { code: 'IDENTITY_CHANGED' }
  }
  if (entry?.stableId && entry.stableId !== verified.stableId && entry.stableId !== verified.currentStableId) {
    throw { code: 'IDENTITY_CHANGED' }
  }
  return { rows, entry, verified, target: { folderId, kind, relPath, revision } } as const
}
