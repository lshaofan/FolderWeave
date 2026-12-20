// @vitest-environment jsdom
import { act, cleanup, fireEvent, render, renderHook, screen, waitFor } from '@testing-library/react'
import { afterEach, expect, it, vi } from 'vitest'
import { invoke } from '@tauri-apps/api/core'
import { Overview } from '../Overview'
import type { FolderPage } from '../bridge/folder'
import type { Catalog, Field, Metadata, Panel, Scope } from '../bridge/catalog'
import { useDirectoryTags } from './useDirectoryTags'

vi.mock('@tauri-apps/api/core', () => ({ invoke: vi.fn() }))
const request = vi.mocked(invoke)

afterEach(() => { cleanup(); request.mockReset() })

const catalog: Catalog = {
  revision: 'catalog-1',
  records: [
    { id: 'first', path: ['说明-v9.md'], kind: 'file', state: 'present', size: 2 },
    { id: 'second', path: ['档案.pdf'], kind: 'file', state: 'present', size: 10 },
    { id: 'unset', path: ['项目-v2.txt'], kind: 'file', state: 'present', size: 1 },
  ],
}

function panel(scope: Scope, fields: Field[], assignments: Metadata['assignments']): Panel {
  return { data: {
    version: 1, scope, canSave: true, revision: 'metadata-1', projectId: 'project',
    canUndoMerge: false, canUndoBatch: false, tags: [], templates: [], fields, assignments,
  }, projects: [] }
}

const projectFields: Field[] = [
  { id: 'projectVersion', name: '版本', kind: 'text', options: [] },
  { id: 'versionNote', name: '版本说明', kind: 'text', options: [] },
  { id: 'otherCase', name: 'version', kind: 'text', options: [] },
  { id: 'versions', name: 'Version', kind: 'multiSelect', options: ['甲', '乙'] },
]
const spaceFields: Field[] = [
  { id: 'versionNumber', name: 'Version', kind: 'number', options: [] },
  { id: 'versionOption', name: '版本', kind: 'singleSelect', options: ['V1.2', '定稿'] },
]
const notify = () => window.dispatchEvent(new CustomEvent('folderweave-change', { detail: { kind: 'metadata' } }))

it('仅合并当前目录两个作用域的显式版本值，保留数字精度并去重', async () => {
  const project = panel('project', projectFields, [
    { recordId: 'first', tagIds: [], values: { projectVersion: ['V1.2'] } },
    { recordId: 'unset', tagIds: [], values: { projectVersion: [' '], versionNote: ['草稿'], otherCase: ['V3'], versions: ['甲'] } },
    { recordId: 'out-of-scope', tagIds: [], values: { projectVersion: ['内部版本'] } },
  ])
  const space = panel('space', spaceFields, [
    { recordId: 'first', tagIds: [], values: { versionOption: ['V1.2'] } },
    { recordId: 'second', tagIds: [], values: { versionNumber: ['1234567891234567.001'], versionOption: ['定稿'] } },
  ])
  request.mockImplementation(async (command, args) => {
    expect(command).toBe('metadata_current')
    return (args as { scope: Scope }).scope === 'project' ? project : space
  })
  const { result } = renderHook(() => useDirectoryTags('session', 'cursor', catalog, () => {}))
  await waitFor(() => expect(result.current?.versions).toEqual(new Map([
    ['first', ['V1.2']], ['second', ['1234567891234567.001', '定稿']],
  ])))
  expect(request.mock.calls).toEqual([
    ['metadata_current', { session: 'session', cursor: 'cursor', scope: 'project' }],
    ['metadata_current', { session: 'session', cursor: 'cursor', scope: 'space' }],
  ])
})

it('跟随元数据开关和当前目录重载，忽略上一次授权范围的迟到读取', async () => {
  let resolveOld: (data: Panel) => void = () => {}
  let holdOld = false
  let version = 'V1'
  request.mockImplementation(async (_, args) => {
    const { scope, cursor } = args as { scope: Scope; cursor: string }
    if (scope === 'space') return { data: null, projects: [] }
    if (cursor === 'old' && holdOld) return new Promise<Panel>(resolve => { resolveOld = resolve })
    return panel('project', projectFields, version ? [
      { recordId: 'first', tagIds: [], values: { projectVersion: [version] } },
    ] : [])
  })
  const onExpired = vi.fn()
  const { result, rerender } = renderHook(({ loaded, cursor }) => useDirectoryTags('session', cursor, loaded, onExpired), {
    initialProps: { loaded: undefined as Catalog | undefined, cursor: 'old' },
  })
  expect(request).not.toHaveBeenCalled()
  expect(result.current).toBeUndefined()
  rerender({ loaded: { ...catalog, records: [] }, cursor: 'old' })
  expect(request).not.toHaveBeenCalled()
  rerender({ loaded: catalog, cursor: 'old' })
  await waitFor(() => expect(result.current?.versions.get('first')).toEqual(['V1']))

  holdOld = true
  act(notify)
  version = 'V2'
  rerender({ loaded: { ...catalog, revision: 'catalog-2' }, cursor: 'new' })
  await waitFor(() => expect(result.current?.versions.get('first')).toEqual(['V2']))
  await act(async () => { resolveOld(panel('project', projectFields, [
    { recordId: 'first', tagIds: [], values: { projectVersion: ['迟到值'] } },
  ])) })
  expect(result.current?.versions.get('first')).toEqual(['V2'])

  version = ''
  act(notify)
  await waitFor(() => expect(result.current?.versions.size).toBe(0))
  rerender({ loaded: undefined, cursor: 'new' })
  expect(result.current).toBeUndefined()
})

it('目录总览在元数据打开时可按填写的版本聚合，关闭时恢复未聚合目录', async () => {
  const page: FolderPage = {
    cursor: 'root', tabId: 'tab', layoutKey: 'project-version-test', storageHint: 'project', git: null,
    page: 0, hasNext: false, breadcrumbs: ['合成目录'], entries: [],
  }
  const props = {
    page, session: 'session', language: 'zh' as const, onExpired: vi.fn(),
    onDirty: vi.fn(), onBusy: vi.fn(), onBrowse: vi.fn(),
  }
  request.mockImplementation(async (command, args) => {
    if (command === 'catalog_read') return catalog
    if (command === 'overview_current') return {
      version: 1, revision: 'overview-1', projectId: 'project', canCreate: true,
      defaultView: 'mindMap', remembered: null, canvasId: null, canvases: [],
    }
    if (command === 'metadata_current' && (args as { scope: Scope }).scope === 'project') return panel('project', projectFields, [
      { recordId: 'first', tagIds: [], values: { projectVersion: ['V1.2'] } },
    ])
    return { data: null, projects: [] }
  })
  const view = render(<Overview {...props} metadata={false}/>)
  await screen.findByRole('button', { name: '说明-v9.md' })
  const option = () => screen.getByRole('option', { name: '版本' }) as HTMLOptionElement
  expect(option().disabled).toBe(true)
  expect(request.mock.calls.some(([command]) => command === 'metadata_current')).toBe(false)

  view.rerender(<Overview {...props} metadata/>)
  await waitFor(() => expect(option().disabled).toBe(false))
  fireEvent.change(screen.getByRole('combobox', { name: '聚合' }), { target: { value: 'version' } })
  expect(screen.queryByRole('button', { name: '说明-v9.md' })).toBeNull()
  fireEvent.click(screen.getByRole('button', { name: 'V1.2 · 1 项' }))
  await screen.findByRole('button', { name: '说明-v9.md' })

  view.rerender(<Overview {...props} metadata={false}/>)
  expect(option().disabled).toBe(true)
  expect(screen.queryByRole('button', { name: 'V1.2 · 1 项' })).toBeNull()
  await screen.findByRole('button', { name: '说明-v9.md' })
})
