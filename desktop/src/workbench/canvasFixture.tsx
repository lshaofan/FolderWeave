import { fireEvent, render, screen } from '@testing-library/react'
import { vi } from 'vitest'
import { invoke } from '@tauri-apps/api/core'
import { createDefaultHubState, type HubProjectCanvasMeta, type HubState, type HubTargetQuery } from '../bridge/hub'
import { HubShell } from './HubShell'

export const send = vi.mocked(invoke)

export function fixture() {
  // 不同用例独立创建同名工作空间；同一用例重复 mount 仍应能验证布局恢复。
  localStorage.removeItem('folderweave:project-view:v1:["s","p"]')
  let state: HubState = { ...createDefaultHubState('s'), revision: 1 }
  state.projects.push({
    id: 'p', name: '档案项目', notes: '', department: '', code: '', projectType: '', stageId: 'stage-plan',
    progress: 0, manualProgress: false, startDate: null, dueDate: null, members: [], inboxItems: [],
    pinned: false, lastOpenedAt: 0, updatedAt: 0, createdAt: 0,
    folders: ['f1', 'f2'].map(id => ({ id, name: id, kind: 'linked', linkedAt: 1, displayPath: '/' + id, status: 'available' })),
    canvasMeta: { nodeStyles: {}, hiddenExts: [], topics: [], links: [], freeCards: [] },
  })
  const meta = () => state.projects[0]!.canvasMeta!
  const writes: HubProjectCanvasMeta[] = []
  const controls = { fail: '', deny: '', resolveError: '', fileName: '合同.txt', ambiguous: false }
  send.mockImplementation(async (cmd, args) => {
    const { query, folderId, canvasMeta } = args as { folderId: string; query: HubTargetQuery; canvasMeta: HubProjectCanvasMeta }
    if (cmd === 'hub_folder_page') throw 'Command hub_folder_page not found'
    if (cmd === 'hub_project_folder_entries' && controls.deny === folderId) throw { code: 'ACCESS_DENIED' }
    if (cmd === 'hub_project_folder_entries') return { folderId, relPath: [], totalCount: 1, truncated: false,
      entries: [{ name: '合同.txt', relPath: ['合同.txt'], kind: 'file', ext: 'txt', sizeBytes: 10, childCount: null, modifiedAt: null }] }
    if (cmd === 'hub_target_resolve') {
      if (controls.resolveError) throw { code: controls.resolveError }
      return { spaceId: 's', projectId: 'p', folderId: query.folderId, kind: query.kind, stableId: (query.kind === 'folder' ? 'dir-' : 'obj-') + query.folderId,
        revision: state.revision, catalogRevision: 'c' + state.revision, relPath: query.kind === 'folder' ? [] : ['合同.txt'] }
    }
    if (cmd === 'hub_canvas_targets') {
      if (controls.deny === query.folderId) throw { code: 'ACCESS_DENIED' }
      return { spaceId: 's', projectId: 'p', folderId: query.folderId, revision: state.revision, catalogRevision: 'c' + state.revision,
        entries: controls.ambiguous ? [] : [
          { kind: 'file', stableId: 'obj-' + query.folderId, relPath: [controls.fileName] },
          { kind: 'folder', stableId: 'dir-' + query.folderId, relPath: [] },
        ], unresolved: controls.ambiguous ? [{ kind: 'file', stableId: 'obj-' + query.folderId, code: 'AMBIGUOUS' }] : [] }
    }
    if (cmd === 'hub_project_canvas_meta_save') {
      writes.push(canvasMeta)
      if (controls.fail) throw { code: controls.fail }
      const persisted = structuredClone(canvasMeta)
      for (const [key, style] of Object.entries(persisted.nodeStyles)) {
        if (!style.target) continue
        const legacy = persisted.nodeStyles[style.target.folderId + '::']
        if (legacy && style.target.stableId === 'dir-' + style.target.folderId && style.target.catalogRevision) {
          legacy.note = ''
          legacy.color = null
        }
        delete style.target.catalogRevision
        if (!style.note && !style.color && style.visibility !== 'private' && style.visibility !== 'internal') delete persisted.nodeStyles[key]
      }
      for (const link of persisted.links) {
        if (link.fromTarget) delete link.fromTarget.catalogRevision
        if (link.toTarget) delete link.toTarget.catalogRevision
      }
      for (const card of persisted.freeCards) {
        if (card.reference) delete card.reference.catalogRevision
        delete card.reconnectFrom
      }
      for (const card of persisted.freeCards) if (card.imageDataUrl) {
        delete card.imageDataUrl
        card.attachmentId = 'private'
      }
      state = { ...state, revision: state.revision + 1, projects: [{ ...state.projects[0]!, canvasMeta: persisted }] }
    }
    if (cmd === 'hub_canvas_image_read') return 'data:image/png;base64,AAAA'
    return state
  })
  const mount = async (mode: 'organize' | 'manage' | 'readOnly' = 'organize') => {
    render(<HubShell host={{ version: '0.1.0', protocol: 1, capabilities: ['hub'] }}
      workspace={{ session: 'session', activeId: 's', mode, spaces: [{ id: 's', name: 's' }] }}
      language="zh" restoreFocus={false}
      themePrefs={{ activeTheme: 'su_bai', followSystem: false, density: 'comfortable', highContrast: false,
        reducedMotion: false, installedThemeName: null }}
      onThemeChange={vi.fn()} onWorkspaceChange={vi.fn()} onToggleLanguage={vi.fn()}
      onExpired={vi.fn()} onOpenFolderPage={vi.fn()} onOpenLegacySuite={vi.fn()} onOpenSpaceFile={vi.fn()} />)
    fireEvent.click(await screen.findByTitle('档案项目'))
    return screen.findAllByTitle('合同.txt')
  }
  return { mount, writes, controls, meta }
}

export const click = (name: string) => fireEvent.click(screen.getByRole('button', { name }))
export const change = (label: string, value: string) => fireEvent.change(screen.getByLabelText(label), { target: { value } })

export function buried() {
  const data = fixture()
  data.meta().links.push({ id: 'link-depth', label: '同号审校', fromKey: 'project:p', toKey: 'target:obj-f1',
    toTarget: { spaceId: 's', projectId: 'p', folderId: 'f1', stableId: 'obj-f1', kind: 'file' } })
  const original = send.getMockImplementation()!
  const path = ['分支', '归档.txt']
  send.mockImplementation(async (cmd, args) => {
    const { folderId, relPath, includeName } = args as { folderId?: string; relPath: string[]; includeName?: string }
    if (cmd === 'hub_canvas_targets') return { spaceId: 's', projectId: 'p', folderId: 'f1', revision: 1,
      catalogRevision: 'c1', entries: [{ stableId: 'obj-f1', kind: 'file', relPath: path }], unresolved: [] }
    if (cmd === 'hub_project_folder_entries' && folderId === 'f1') {
      const child = path[relPath.length]
      return { folderId, relPath, totalCount: 250, truncated: true, entries: includeName === child
        ? [{ name: child, relPath: [...relPath, child], kind: relPath.length ? 'file' : 'folder', ext: null }]
        : [] }
    }
    return original(cmd, args)
  })
  return data
}
