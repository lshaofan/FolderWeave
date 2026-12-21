// @vitest-environment jsdom
import { useState } from 'react'
import { cleanup, fireEvent, render, screen, waitFor, within } from '@testing-library/react'
import { afterEach, describe, expect, it, vi } from 'vitest'
import { invoke } from '@tauri-apps/api/core'
import fixture from '../../tests/library-knowledge-v1.json'
import {
  exportKnowledgeBundle,
  listLibraryItems,
  readExternalMarkdownStatus,
  readKnowledgePage,
  registerLibraryItem,
  restoreKnowledgeVersion,
  toggleExternalMarkdownEdit,
  type ExternalMarkdownStatus,
  type KnowledgeExportResult,
  type KnowledgePage,
  type LibraryItem,
} from './bridge/knowledge'
import { KnowledgeHubPage } from './KnowledgeHubPage'
import type { KnowledgeLanguage } from './KnowledgeCopy'

vi.mock('@tauri-apps/api/core', () => ({ invoke: vi.fn() }))
const host = vi.mocked(invoke)

const managedAbolishedItem: LibraryItem = {
  version: 1,
  id: '33333333-3333-4333-8333-333333333333',
  scope: 'project',
  title: '旧版防火设计规范',
  category: 'standard',
  storageMode: 'managed',
  standardCode: 'GB 50016-2006',
  validity: 'repealed',
  supersededById: 'GB 50016-2014',
  referencedProjectCount: 4,
}

const extraValidityItems: LibraryItem[] = [
  fixture.libraryItem as LibraryItem,
  managedAbolishedItem,
  {
    version: 1,
    id: '44444444-4444-4444-8444-444444444444',
    scope: 'space',
    title: '旧版无障碍设计规范',
    category: 'standard',
    storageMode: 'referenced',
    standardCode: 'GB 50763-2012',
    validity: 'superseded',
    supersededById: 'GB 55019-2021',
    referencedProjectCount: 1,
  },
  {
    version: 1,
    id: '55555555-5555-4555-8555-555555555555',
    scope: 'space',
    title: '绿色建筑评价新标',
    category: 'regulation',
    storageMode: 'managed',
    standardCode: 'GB/T 50378-2026',
    validity: 'upcoming',
    supersededById: null,
    referencedProjectCount: 0,
  },
  {
    version: 1,
    id: '66666666-6666-4666-8666-666666666666',
    scope: 'project',
    title: '地方审查要点汇编',
    category: 'technology',
    storageMode: 'referenced',
    standardCode: null,
    validity: 'unverified',
    supersededById: null,
    referencedProjectCount: 3,
  },
]

function mockKnowledgeHost(overrides?: {
  libraryItems?: LibraryItem[]
  registeredItem?: LibraryItem
  knowledgePage?: KnowledgePage
  restoredPage?: KnowledgePage
  externalMarkdown?: ExternalMarkdownStatus
  knowledgeExport?: KnowledgeExportResult
}) {
  const libraryItems = overrides?.libraryItems ?? [fixture.libraryItem as LibraryItem]
  const registeredItem = overrides?.registeredItem ?? (fixture.libraryItem as LibraryItem)
  let knowledgePage = overrides?.knowledgePage ?? (fixture.knowledgePage as KnowledgePage)
  const restoredPage =
    overrides?.restoredPage ??
    ({
      ...knowledgePage,
      historyCount: knowledgePage.historyCount + 1,
    } as KnowledgePage)
  let externalMarkdown =
    overrides?.externalMarkdown ?? (fixture.externalMarkdown as ExternalMarkdownStatus)
  const knowledgeExport =
    overrides?.knowledgeExport ?? (fixture.knowledgeExport as KnowledgeExportResult)

  host.mockImplementation(async (command, args) => {
    if (command === 'knowledge_library_list') {
      return { version: 1, items: libraryItems }
    }
    if (command === 'knowledge_library_register') {
      return registeredItem
    }
    if (command === 'knowledge_page_read') {
      return knowledgePage
    }
    if (command === 'knowledge_version_restore') {
      knowledgePage = restoredPage
      return restoredPage
    }
    if (command === 'knowledge_external_markdown_status') {
      return externalMarkdown
    }
    if (command === 'knowledge_external_markdown_toggle_edit') {
      const { enabled } = args as { enabled: boolean }
      externalMarkdown = { ...externalMarkdown, editEnabled: enabled }
      return externalMarkdown
    }
    if (command === 'knowledge_bundle_export') {
      return knowledgeExport
    }
    throw new Error(`unexpected command ${String(command)}`)
  })
}

afterEach(() => {
  cleanup()
  vi.resetAllMocks()
})

describe('knowledge bridge contracts (v1)', () => {
  it('aligns all 7 bridge commands with tests/library-knowledge-v1.json', async () => {
    mockKnowledgeHost()

    const listed = await listLibraryItems('sess-1', 'cur-1', 'space')
    expect(listed).toEqual({ version: 1, items: [fixture.libraryItem] })
    expect(host).toHaveBeenCalledWith('knowledge_library_list', {
      version: 1,
      session: 'sess-1',
      cursor: 'cur-1',
      scope: 'space',
    })

    const registered = await registerLibraryItem('sess-1', 'cur-1', {
      scope: 'space',
      title: '民用建筑设计统一标准',
      category: 'standard',
      storageMode: 'referenced',
      standardCode: 'GB 50352-2019',
      validity: 'active',
    })
    expect(registered).toEqual(fixture.libraryItem)
    expect(host).toHaveBeenCalledWith('knowledge_library_register', {
      version: 1,
      session: 'sess-1',
      cursor: 'cur-1',
      item: {
        version: 1,
        scope: 'space',
        title: '民用建筑设计统一标准',
        category: 'standard',
        storageMode: 'referenced',
        standardCode: 'GB 50352-2019',
        validity: 'active',
        supersededById: null,
      },
    })

    const page = await readKnowledgePage('sess-1', 'cur-1', fixture.knowledgePage.id)
    expect(page).toEqual(fixture.knowledgePage)
    expect(host).toHaveBeenCalledWith('knowledge_page_read', {
      version: 1,
      session: 'sess-1',
      cursor: 'cur-1',
      pageId: fixture.knowledgePage.id,
    })

    const restored = await restoreKnowledgeVersion('sess-1', 'cur-1', fixture.knowledgePage.id, {
      versionId: 'v1-snapshot',
      backupCurrent: true,
    })
    expect(restored.version).toBe(1)
    expect(restored.historyCount).toBe(3)
    expect(host).toHaveBeenCalledWith('knowledge_version_restore', {
      version: 1,
      session: 'sess-1',
      cursor: 'cur-1',
      pageId: fixture.knowledgePage.id,
      backupCurrent: true,
      versionId: 'v1-snapshot',
    })

    const extStatus = await readExternalMarkdownStatus('sess-1', 'cur-1')
    expect(extStatus).toEqual(fixture.externalMarkdown)
    expect(host).toHaveBeenCalledWith('knowledge_external_markdown_status', {
      version: 1,
      session: 'sess-1',
      cursor: 'cur-1',
    })

    const toggled = await toggleExternalMarkdownEdit('sess-1', 'cur-1', true)
    expect(toggled).toEqual({
      ...fixture.externalMarkdown,
      editEnabled: true,
    })
    expect(host).toHaveBeenCalledWith('knowledge_external_markdown_toggle_edit', {
      version: 1,
      session: 'sess-1',
      cursor: 'cur-1',
      enabled: true,
      acknowledgeConflictCheck: true,
    })

    const exported = await exportKnowledgeBundle('sess-1', 'cur-1', {
      format: 'markdownBundle',
    })
    expect(exported).toEqual(fixture.knowledgeExport)
    expect(host).toHaveBeenCalledWith('knowledge_bundle_export', {
      version: 1,
      session: 'sess-1',
      cursor: 'cur-1',
      options: {
        version: 1,
        format: 'markdownBundle',
        includeAttachments: true,
        rewriteRelativeLinks: true,
        excludePrivate: true,
      },
    })
  })

  it('rejects version: 2 responses and inputs with UNSUPPORTED_VERSION across all 7 commands', async () => {
    host.mockResolvedValue({ version: 2 })

    await expect(listLibraryItems('sess-1', 'cur-1')).rejects.toEqual({
      code: 'UNSUPPORTED_VERSION',
    })
    await expect(
      registerLibraryItem('sess-1', 'cur-1', { title: '民用建筑设计统一标准' }),
    ).rejects.toEqual({ code: 'UNSUPPORTED_VERSION' })
    await expect(readKnowledgePage('sess-1', 'cur-1')).rejects.toEqual({
      code: 'UNSUPPORTED_VERSION',
    })
    await expect(restoreKnowledgeVersion('sess-1', 'cur-1', 'page-1')).rejects.toEqual({
      code: 'UNSUPPORTED_VERSION',
    })
    await expect(readExternalMarkdownStatus('sess-1', 'cur-1')).rejects.toEqual({
      code: 'UNSUPPORTED_VERSION',
    })
    await expect(toggleExternalMarkdownEdit('sess-1', 'cur-1', true)).rejects.toEqual({
      code: 'UNSUPPORTED_VERSION',
    })
    await expect(exportKnowledgeBundle('sess-1', 'cur-1')).rejects.toEqual({
      code: 'UNSUPPORTED_VERSION',
    })

    // Also rejects listLibraryItems when a nested item carries version: 2
    host.mockResolvedValueOnce({
      version: 1,
      items: [{ ...fixture.libraryItem, version: 2 }],
    })
    await expect(listLibraryItems('sess-1', 'cur-1')).rejects.toEqual({
      code: 'UNSUPPORTED_VERSION',
    })

    // Rejects unsupported input versions before calling host
    host.mockClear()
    await expect(
      registerLibraryItem('sess-1', 'cur-1', { version: 2, title: '标准' }),
    ).rejects.toEqual({ code: 'UNSUPPORTED_VERSION' })
    await expect(
      restoreKnowledgeVersion('sess-1', 'cur-1', 'page-1', { version: 2 }),
    ).rejects.toEqual({ code: 'UNSUPPORTED_VERSION' })
    await expect(
      toggleExternalMarkdownEdit('sess-1', 'cur-1', true, { version: 2 }),
    ).rejects.toEqual({ code: 'UNSUPPORTED_VERSION' })
    await expect(exportKnowledgeBundle('sess-1', 'cur-1', { version: 2 })).rejects.toEqual({
      code: 'UNSUPPORTED_VERSION',
    })
    expect(host).not.toHaveBeenCalled()
  })

  it('rejects empty or unsafe parameters before invoking host', async () => {
    await expect(
      registerLibraryItem('sess-1', 'cur-1', { title: '   ' }),
    ).rejects.toEqual({ code: 'INVALID_LIBRARY_TITLE' })
    await expect(
      registerLibraryItem('sess-1', 'cur-1', { title: 'bad\u0000title' }),
    ).rejects.toEqual({ code: 'INVALID_LIBRARY_TITLE' })
    await expect(restoreKnowledgeVersion('sess-1', 'cur-1', '   ')).rejects.toEqual({
      code: 'INVALID_PAGE_ID',
    })
    expect(host).not.toHaveBeenCalled()
  })
})

describe('KnowledgeHubPage UI (G01-G09)', () => {
  it('renders library validity states, referenced vs managed copies, affected projects, and non-modal removal without deleting originals', async () => {
    mockKnowledgeHost({
      libraryItems: extraValidityItems,
      registeredItem: {
        version: 1,
        id: '77777777-7777-4777-8777-777777777777',
        scope: 'space',
        title: '建筑设计防火规范',
        category: 'standard',
        storageMode: 'managed',
        standardCode: 'GB 50016-2014',
        validity: 'active',
        supersededById: null,
        referencedProjectCount: 0,
      },
    })

    const { container } = render(
      <KnowledgeHubPage session="sess-1" cursor="cur-1" language="zh" />,
    )

    expect(container.querySelector('dialog')).toBeNull()
    expect(screen.queryByRole('dialog')).toBeNull()

    await waitFor(() => {
      expect(screen.getByText('民用建筑设计统一标准')).toBeTruthy()
    })

    // Standard code, affected projects, referenced vs managed badges, all 5 validity labels
    expect(screen.getByText('编号：GB 50352-2019')).toBeTruthy()
    expect(screen.getByText('受影响项目 2 个')).toBeTruthy()
    expect(screen.getByText('已被替代：GB 50016-2014')).toBeTruthy()
    expect(screen.getAllByText('引用原件', { selector: 'span' }).length).toBeGreaterThanOrEqual(1)
    expect(screen.getAllByText('托管副本', { selector: 'span' }).length).toBeGreaterThanOrEqual(1)

    expect(screen.getByText('现行', { selector: 'span' })).toBeTruthy()
    expect(screen.getByText('废止', { selector: 'span' })).toBeTruthy()
    expect(screen.getByText('被替代', { selector: 'span' })).toBeTruthy()
    expect(screen.getByText('待实施', { selector: 'span' })).toBeTruthy()
    expect(screen.getByText('待核实', { selector: 'span' })).toBeTruthy()

    // Permanent removal safety notice
    expect(screen.getByText(/移除资料条目仅删除织档记录，绝不删除或移动外部原件/)).toBeTruthy()

    // Inline (non-modal) remove confirmation explicitly confirms external original is untouched
    const activeItemCard = screen.getByText('民用建筑设计统一标准').closest('li') as HTMLElement
    fireEvent.click(within(activeItemCard).getByRole('button', { name: '移除条目' }))
    expect(container.querySelector('dialog')).toBeNull()
    expect(
      within(activeItemCard).getByText(/此操作不会删除或移动磁盘上的外部原件/),
    ).toBeTruthy()

    fireEvent.click(within(activeItemCard).getByRole('button', { name: '确认仅移除记录' }))
    expect(screen.queryByText('民用建筑设计统一标准')).toBeNull()
    expect(screen.getByText(/外部原件未被删除/)).toBeTruthy()

    // Register a new managed library item inline
    fireEvent.change(screen.getByLabelText('资料标题'), {
      target: { value: '建筑设计防火规范' },
    })
    fireEvent.change(screen.getByLabelText('保存方式'), { target: { value: 'managed' } })
    fireEvent.change(screen.getByLabelText('规范编号'), {
      target: { value: 'GB 50016-2014' },
    })
    fireEvent.click(screen.getByRole('button', { name: '登记资料条目' }))

    await waitFor(() => {
      expect(screen.getByText('建筑设计防火规范')).toBeTruthy()
    })
    expect(screen.getByText('已登记资料条目「建筑设计防火规范」。')).toBeTruthy()
  })

  it('supports arrow-key tab navigation across all 3 sections', () => {
    mockKnowledgeHost()
    render(<KnowledgeHubPage session="sess-1" cursor="cur-1" language="zh" />)

    const libraryTab = screen.getByRole('tab', { name: '资料库与规范有效性' })
    const pagesTab = screen.getByRole('tab', { name: '块编辑知识页与双链历史' })
    const externalTab = screen.getByRole('tab', { name: '外部 Markdown 与整库导出' })

    libraryTab.focus()
    fireEvent.keyDown(libraryTab, { key: 'ArrowRight' })
    expect(pagesTab.getAttribute('aria-selected')).toBe('true')
    expect(document.activeElement).toBe(pagesTab)

    fireEvent.keyDown(pagesTab, { key: 'ArrowRight' })
    expect(externalTab.getAttribute('aria-selected')).toBe('true')
    expect(document.activeElement).toBe(externalTab)

    fireEvent.keyDown(externalTab, { key: 'ArrowLeft' })
    expect(pagesTab.getAttribute('aria-selected')).toBe('true')
    expect(document.activeElement).toBe(pagesTab)

    fireEvent.keyDown(pagesTab, { key: 'End' })
    expect(externalTab.getAttribute('aria-selected')).toBe('true')

    fireEvent.keyDown(externalTab, { key: 'Home' })
    expect(libraryTab.getAttribute('aria-selected')).toBe('true')
  })

  it('displays block knowledge page, links, auto-save ON vs auto-backup default OFF, and pre-restore backup flow', async () => {
    mockKnowledgeHost()
    render(
      <KnowledgeHubPage
        session="sess-1"
        cursor="cur-1"
        language="zh"
        initialTab="pages"
        pageId={fixture.knowledgePage.id}
      />,
    )

    await waitFor(() => {
      expect(screen.getByText('设计规范核对笔记')).toBeTruthy()
    })

    // Blocks & bidirectional link metrics
    expect(screen.getByText('消防疏散')).toBeTruthy()
    expect(screen.getByText('参见 [[民用建筑设计统一标准]] 与 @图纸')).toBeTruthy()
    expect(screen.getByText('[[民用建筑设计统一标准]]')).toBeTruthy()
    expect(screen.getAllByText('反链数 1').length).toBeGreaterThanOrEqual(1)
    expect(screen.getAllByText('历史版本 2 个').length).toBeGreaterThanOrEqual(1)

    // Auto-save ON and periodic auto-backup OFF notices
    expect(screen.getByText('当前编辑自动保存：已开启')).toBeTruthy()
    expect(screen.getByText('周期自动备份：默认关闭')).toBeTruthy()

    // Pre-restore backup notice and restore action
    expect(screen.getByText(/恢复前自动留底/)).toBeTruthy()
    fireEvent.change(screen.getByLabelText('目标历史版本（可选）'), {
      target: { value: 'v1-20261220' },
    })
    fireEvent.click(screen.getByRole('button', { name: '留底并恢复历史版本' }))

    await waitFor(() => {
      expect(host).toHaveBeenCalledWith('knowledge_version_restore', {
        version: 1,
        session: 'sess-1',
        cursor: 'cur-1',
        pageId: fixture.knowledgePage.id,
        backupCurrent: true,
        versionId: 'v1-20261220',
      })
    })
    expect(screen.getByText(/已完成恢复前自动留底|完成恢复前自动留底/)).toBeTruthy()
    expect(screen.getAllByText('历史版本 3 个').length).toBeGreaterThanOrEqual(1)
  })

  it('shows external Markdown default read-only, protected dirs, conflict alert, and bundle export lossy conversions', async () => {
    mockKnowledgeHost({
      externalMarkdown: {
        ...(fixture.externalMarkdown as ExternalMarkdownStatus),
        conflictDetected: true,
      },
    })

    render(
      <KnowledgeHubPage session="sess-1" cursor="cur-1" language="zh" initialTab="external" />,
    )

    await waitFor(() => {
      expect(host).toHaveBeenCalledWith('knowledge_external_markdown_status', {
        version: 1,
        session: 'sess-1',
        cursor: 'cur-1',
      })
    })

    // Default read-only + protected directories + external modification conflict alert
    expect(screen.getByText('默认只读')).toBeTruthy()
    expect(screen.getByText('外部写入已锁定（只读）')).toBeTruthy()
    expect(screen.getByText('.git')).toBeTruthy()
    expect(screen.getByText('.obsidian')).toBeTruthy()
    expect(screen.getByRole('alert').textContent).toContain('检测到外部修改冲突')

    // Explicitly toggle edit permission
    fireEvent.click(screen.getByRole('button', { name: '显式启用外部编辑' }))
    await waitFor(() => {
      expect(host).toHaveBeenCalledWith('knowledge_external_markdown_toggle_edit', {
        version: 1,
        session: 'sess-1',
        cursor: 'cur-1',
        enabled: true,
        acknowledgeConflictCheck: true,
      })
    })
    expect(screen.getByText('已显式开启编辑')).toBeTruthy()

    // Execute full knowledge bundle export and inspect stats + lossy conversion list
    fireEvent.click(screen.getByRole('button', { name: '执行整库导出' }))
    await waitFor(() => {
      expect(screen.getByText('整库导出核验结果')).toBeTruthy()
    })
    expect(screen.getByText('已重写为相对链接')).toBeTruthy()
    expect(screen.getByText('有损转换清单（1 项）')).toBeTruthy()
    expect(screen.getByText('折叠块已降级为标准引用块')).toBeTruthy()
    expect(screen.getByText('已完成整库导出，共 2 个页面、1 个附件。')).toBeTruthy()
  })

  it('switches cleanly between Chinese and English across all 3 sections', async () => {
    mockKnowledgeHost()

    function BilingualHost() {
      const [language, setLanguage] = useState<KnowledgeLanguage>('zh')
      return (
        <KnowledgeHubPage
          session="sess-1"
          cursor="cur-1"
          language={language}
          onLanguageChange={setLanguage}
          initialLibraryItems={[fixture.libraryItem as LibraryItem]}
          initialKnowledgePage={fixture.knowledgePage as KnowledgePage}
          initialExternalMarkdown={{
            ...(fixture.externalMarkdown as ExternalMarkdownStatus),
            conflictDetected: true,
          }}
          initialKnowledgeExport={fixture.knowledgeExport as KnowledgeExportResult}
        />
      )
    }

    render(<BilingualHost />)
    expect(screen.getByText('资料库与知识库')).toBeTruthy()
    expect(screen.getByText('受影响项目 2 个')).toBeTruthy()

    // Switch to English
    fireEvent.click(screen.getByRole('button', { name: 'EN' }))
    expect(screen.getByText('Library & Knowledge Hub')).toBeTruthy()
    expect(screen.getByRole('tab', { name: 'Library & Standard Validity' })).toBeTruthy()
    expect(screen.getByRole('tab', { name: 'Block Pages, Links & History' })).toBeTruthy()
    expect(screen.getByRole('tab', { name: 'External Markdown & Export' })).toBeTruthy()
    expect(screen.getByText('2 affected projects')).toBeTruthy()
    expect(screen.getByText('Referenced original', { selector: 'span' })).toBeTruthy()

    // Check Pages tab in English
    fireEvent.click(screen.getByRole('tab', { name: 'Block Pages, Links & History' }))
    expect(screen.getByText('Current edit auto-save: ON')).toBeTruthy()
    expect(screen.getByText('Periodic auto-backup: OFF by default')).toBeTruthy()
    expect(screen.getByText(/Automatic pre-restore backup/)).toBeTruthy()

    // Check External & Export tab in English
    fireEvent.click(screen.getByRole('tab', { name: 'External Markdown & Export' }))
    expect(screen.getByText('Read-only by default')).toBeTruthy()
    expect(screen.getByRole('alert').textContent).toContain(
      'External modification conflict detected',
    )
    expect(screen.getByText('Lossy conversions (1)')).toBeTruthy()
    expect(screen.getByText('折叠块已降级为标准引用块')).toBeTruthy()

    // Switch back to Chinese
    fireEvent.click(screen.getByRole('button', { name: '中文' }))
    expect(screen.getByText('资料库与知识库')).toBeTruthy()
  })

  it('enforces readOnly mode and inline validation without calling host', () => {
    mockKnowledgeHost()

    const { rerender } = render(
      <KnowledgeHubPage
        session="sess-1"
        cursor="cur-1"
        initialLibraryItems={[fixture.libraryItem as LibraryItem]}
        initialKnowledgePage={fixture.knowledgePage as KnowledgePage}
        initialExternalMarkdown={fixture.externalMarkdown as ExternalMarkdownStatus}
      />,
    )

    // Blank title triggers inline validation error without invoking host
    fireEvent.click(screen.getByRole('button', { name: '登记资料条目' }))
    expect(screen.getByRole('alert').textContent).toContain('资料标题不能为空')
    expect(host).not.toHaveBeenCalled()

    // Uncontrolled language toggle works
    fireEvent.click(screen.getByRole('button', { name: 'EN' }))
    expect(screen.getByText('Library & Knowledge Hub')).toBeTruthy()
    fireEvent.click(screen.getByRole('button', { name: '中文' }))

    // Read-only mode disables write buttons across sections
    rerender(
      <KnowledgeHubPage
        session="sess-1"
        cursor="cur-1"
        readOnly
        initialLibraryItems={[fixture.libraryItem as LibraryItem]}
        initialKnowledgePage={fixture.knowledgePage as KnowledgePage}
        initialExternalMarkdown={fixture.externalMarkdown as ExternalMarkdownStatus}
      />,
    )
    expect(screen.getByText(/当前处于只读或资料整理模式/)).toBeTruthy()
    expect(
      (screen.getByRole('button', { name: '登记资料条目' }) as HTMLButtonElement).disabled,
    ).toBe(true)

    fireEvent.click(screen.getByRole('tab', { name: '块编辑知识页与双链历史' }))
    expect(
      (screen.getByRole('button', { name: '留底并恢复历史版本' }) as HTMLButtonElement).disabled,
    ).toBe(true)

    fireEvent.click(screen.getByRole('tab', { name: '外部 Markdown 与整库导出' }))
    expect(
      (screen.getByRole('button', { name: '显式启用外部编辑' }) as HTMLButtonElement).disabled,
    ).toBe(true)
    expect(
      (screen.getByRole('button', { name: '执行整库导出' }) as HTMLButtonElement).disabled,
    ).toBe(true)
  })
})
