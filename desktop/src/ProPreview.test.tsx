// @vitest-environment jsdom
import { useState } from 'react'
import { cleanup, fireEvent, render, screen, waitFor, within } from '@testing-library/react'
import { afterEach, describe, expect, it, vi } from 'vitest'
import { invoke } from '@tauri-apps/api/core'
import fixture from '../../tests/pro-preview-v1.json'
import {
  compareFilesPro,
  convertOfflineCopy,
  inspectCadDocument,
  listAnnotations,
  readAlbumSummary,
  readDocumentPreview,
  readOcrIndexStatus,
  saveAnnotation,
  updateOcrIndexSettings,
  type AlbumSummary,
  type CadInspect,
  type ConversionResult,
  type DiffReport,
  type DocumentPreview,
  type OcrIndexStatus,
  type ProAnnotation,
} from './bridge/proPreview'
import { ProPreviewStudio } from './ProPreviewStudio'
import type { ProPreviewLanguage } from './ProPreviewCopy'

vi.mock('@tauri-apps/api/core', () => ({ invoke: vi.fn() }))
const host = vi.mocked(invoke)

function mockProPreviewHost(overrides?: {
  documentPreview?: DocumentPreview
  cadInspect?: CadInspect
  albumSummary?: AlbumSummary
  annotations?: ProAnnotation[]
  ocrIndexStatus?: OcrIndexStatus
  diffReport?: DiffReport
  conversionResult?: ConversionResult
}) {
  let documentPreview: DocumentPreview =
    overrides?.documentPreview ?? (fixture.documentPreview as DocumentPreview)
  let cadInspect: CadInspect = overrides?.cadInspect ?? (fixture.cadInspect as CadInspect)
  let albumSummary: AlbumSummary = overrides?.albumSummary ?? (fixture.albumSummary as AlbumSummary)
  const annotations: ProAnnotation[] = overrides?.annotations ?? [
    fixture.annotation as ProAnnotation,
  ]
  let ocrIndexStatus: OcrIndexStatus =
    overrides?.ocrIndexStatus ?? (fixture.ocrIndexStatus as OcrIndexStatus)
  const diffReport: DiffReport = overrides?.diffReport ?? (fixture.diffReport as DiffReport)
  const conversionResult: ConversionResult =
    overrides?.conversionResult ?? (fixture.conversionResult as ConversionResult)

  host.mockImplementation(async (command, args) => {
    const payload = (args ?? {}) as Record<string, unknown>

    if (command === 'pro_preview_document_read') {
      const viewMode = (payload.viewMode as DocumentPreview['viewMode']) ?? documentPreview.viewMode
      const format = (payload.format as DocumentPreview['format']) ?? documentPreview.format
      documentPreview = { ...documentPreview, viewMode, format }
      return documentPreview
    }
    if (command === 'pro_preview_cad_inspect') {
      const space = (payload.space as CadInspect['space']) ?? cadInspect.space
      const hidden = (payload.hiddenLayers as string[] | undefined) ?? []
      const layers = cadInspect.layers.map(layer => ({
        ...layer,
        visible: !hidden.includes(layer.name),
      }))
      cadInspect = { ...cadInspect, space, layers }
      return cadInspect
    }
    if (command === 'pro_preview_album_summary') {
      const showGps = Boolean(payload.showGps)
      albumSummary = {
        ...albumSummary,
        showGps,
        groups: albumSummary.groups.map(group => ({
          ...group,
          ...(showGps ? { gpsSummary: '31.23°N, 121.47°E' } : {}),
        })),
      }
      return albumSummary
    }
    if (command === 'pro_preview_annotations_list') {
      return { version: 1, items: annotations }
    }
    if (command === 'pro_preview_annotation_save') {
      const input = payload.annotation as Omit<ProAnnotation, 'id' | 'needsReview' | 'sourceSha256'> & {
        sourceSha256?: string
      }
      const created: ProAnnotation = {
        version: 1,
        id: '33333333-3333-4333-8333-333333333333',
        recordId: input.recordId,
        kind: input.kind,
        text: input.text,
        sourceSha256: input.sourceSha256 ?? fixture.annotation.sourceSha256,
        needsReview: false,
        anchor: input.anchor,
        ...(input.excerpt ? { excerpt: input.excerpt } : {}),
      }
      return created
    }
    if (command === 'pro_preview_ocr_status') {
      return ocrIndexStatus
    }
    if (command === 'pro_preview_ocr_settings_update') {
      const settings = payload.settings as OcrIndexStatus
      ocrIndexStatus = {
        ...ocrIndexStatus,
        version: 1,
        ocrEnabled: settings.ocrEnabled,
        officeFullTextEnabled: settings.officeFullTextEnabled,
        archiveIndexEnabled: settings.archiveIndexEnabled,
        snapshotIndexEnabled: settings.snapshotIndexEnabled,
        paused: settings.paused,
      }
      return ocrIndexStatus
    }
    if (command === 'pro_preview_compare') {
      const kind = (payload.kind as DiffReport['kind']) ?? diffReport.kind
      return { ...diffReport, kind }
    }
    if (command === 'pro_preview_convert_offline') {
      const request = payload.request as {
        sourceFormat: string
        targetFormat: string
        outputName: string
      }
      return {
        ...conversionResult,
        sourceFormat: request.sourceFormat,
        targetFormat: request.targetFormat,
        outputName: request.outputName,
      }
    }
    throw new Error(`unexpected command ${String(command)}`)
  })
}

afterEach(() => {
  cleanup()
  vi.resetAllMocks()
})

describe('proPreview bridge contracts (v1)', () => {
  it('matches tests/pro-preview-v1.json across all 9 pro-preview commands', async () => {
    mockProPreviewHost()

    const doc = await readDocumentPreview('sess-1', 'cur-1', 'doc-1')
    expect(doc).toEqual(fixture.documentPreview)
    expect(host).toHaveBeenCalledWith('pro_preview_document_read', {
      version: 1,
      session: 'sess-1',
      cursor: 'cur-1',
      recordId: 'doc-1',
    })

    const cad = await inspectCadDocument('sess-1', 'cur-1', 'cad-1')
    expect(cad).toEqual(fixture.cadInspect)
    expect(host).toHaveBeenCalledWith('pro_preview_cad_inspect', {
      version: 1,
      session: 'sess-1',
      cursor: 'cur-1',
      recordId: 'cad-1',
    })

    const album = await readAlbumSummary('sess-1', 'cur-1')
    expect(album).toEqual(fixture.albumSummary)
    expect(album.showGps).toBe(false)
    expect(host).toHaveBeenCalledWith('pro_preview_album_summary', {
      version: 1,
      session: 'sess-1',
      cursor: 'cur-1',
      showGps: false,
    })

    const listed = await listAnnotations('sess-1', 'cur-1', 'doc-1')
    expect(listed).toEqual({ version: 1, items: [fixture.annotation] })
    expect(host).toHaveBeenCalledWith('pro_preview_annotations_list', {
      version: 1,
      session: 'sess-1',
      cursor: 'cur-1',
      recordId: 'doc-1',
    })

    const saved = await saveAnnotation('sess-1', 'cur-1', {
      recordId: fixture.annotation.recordId,
      kind: fixture.annotation.kind,
      text: fixture.annotation.text,
      sourceSha256: fixture.annotation.sourceSha256,
      anchor: fixture.annotation.anchor as ProAnnotation['anchor'],
    })
    expect(saved.version).toBe(1)
    expect(saved.text).toBe(fixture.annotation.text)
    expect(saved.anchor).toEqual(fixture.annotation.anchor)

    const ocr = await readOcrIndexStatus('sess-1', 'cur-1')
    expect(ocr).toEqual(fixture.ocrIndexStatus)
    expect(ocr.ocrEnabled).toBe(false)
    expect(ocr.officeFullTextEnabled).toBe(false)
    expect(ocr.archiveIndexEnabled).toBe(false)
    expect(ocr.snapshotIndexEnabled).toBe(false)

    const updatedOcr = await updateOcrIndexSettings('sess-1', 'cur-1', {
      ocrEnabled: true,
      officeFullTextEnabled: false,
      archiveIndexEnabled: false,
      snapshotIndexEnabled: false,
      paused: true,
    })
    expect(updatedOcr.ocrEnabled).toBe(true)
    expect(updatedOcr.paused).toBe(true)

    const diff = await compareFilesPro('sess-1', 'cur-1', 'doc-1', 'doc-2', 'text')
    expect(diff).toEqual(fixture.diffReport)

    const converted = await convertOfflineCopy('sess-1', 'cur-1', {
      recordId: 'doc-1',
      sourceFormat: fixture.conversionResult.sourceFormat,
      targetFormat: fixture.conversionResult.targetFormat,
      outputName: fixture.conversionResult.outputName,
    })
    expect(converted).toEqual(fixture.conversionResult)
  })

  it('rejects unsupported protocol versions with UNSUPPORTED_VERSION across all 9 commands', async () => {
    host.mockResolvedValue({ version: 2 })

    await expect(readDocumentPreview('sess-1', 'cur-1', 'doc-1')).rejects.toEqual({
      code: 'UNSUPPORTED_VERSION',
    })
    await expect(inspectCadDocument('sess-1', 'cur-1', 'cad-1')).rejects.toEqual({
      code: 'UNSUPPORTED_VERSION',
    })
    await expect(readAlbumSummary('sess-1', 'cur-1')).rejects.toEqual({
      code: 'UNSUPPORTED_VERSION',
    })
    await expect(listAnnotations('sess-1', 'cur-1')).rejects.toEqual({
      code: 'UNSUPPORTED_VERSION',
    })
    await expect(
      saveAnnotation('sess-1', 'cur-1', {
        recordId: 'doc-1',
        kind: 'highlight',
        text: '核对',
        anchor: { type: 'pdfPageRect', page: 1, x: 0, y: 0, width: 10, height: 10 },
      }),
    ).rejects.toEqual({ code: 'UNSUPPORTED_VERSION' })
    await expect(readOcrIndexStatus('sess-1', 'cur-1')).rejects.toEqual({
      code: 'UNSUPPORTED_VERSION',
    })
    await expect(
      updateOcrIndexSettings('sess-1', 'cur-1', {
        ocrEnabled: false,
        officeFullTextEnabled: false,
        archiveIndexEnabled: false,
        snapshotIndexEnabled: false,
        paused: false,
      }),
    ).rejects.toEqual({ code: 'UNSUPPORTED_VERSION' })
    await expect(compareFilesPro('sess-1', 'cur-1', 'a', 'b')).rejects.toEqual({
      code: 'UNSUPPORTED_VERSION',
    })
    await expect(
      convertOfflineCopy('sess-1', 'cur-1', {
        recordId: 'doc-1',
        sourceFormat: 'markdown',
        targetFormat: 'html',
        outputName: 'out.html',
      }),
    ).rejects.toEqual({ code: 'UNSUPPORTED_VERSION' })

    // Item-level version mismatch inside listAnnotations
    host.mockResolvedValueOnce({ version: 1, items: [{ ...fixture.annotation, version: 3 }] })
    await expect(listAnnotations('sess-1', 'cur-1')).rejects.toEqual({
      code: 'UNSUPPORTED_VERSION',
    })

    // Input-level version mismatch rejected before calling host
    host.mockClear()
    await expect(
      readDocumentPreview('sess-1', 'cur-1', 'doc-1', { version: 9 }),
    ).rejects.toEqual({ code: 'UNSUPPORTED_VERSION' })
    await expect(
      convertOfflineCopy('sess-1', 'cur-1', {
        version: 4,
        recordId: 'doc-1',
        sourceFormat: 'markdown',
        targetFormat: 'html',
        outputName: 'out.html',
      }),
    ).rejects.toEqual({ code: 'UNSUPPORTED_VERSION' })
    expect(host).not.toHaveBeenCalled()
  })

  it('validates invalid parameters locally before invoking host', async () => {
    await expect(
      saveAnnotation('sess-1', 'cur-1', {
        recordId: 'doc-1',
        kind: 'note',
        text: '   ',
        anchor: { type: 'codeLine', line: 3 },
      }),
    ).rejects.toEqual({ code: 'INVALID_ANNOTATION_TEXT' })
    await expect(compareFilesPro('sess-1', 'cur-1', '', 'doc-2')).rejects.toEqual({
      code: 'INVALID_COMPARE_TARGET',
    })
    await expect(
      convertOfflineCopy('sess-1', 'cur-1', {
        recordId: 'doc-1',
        sourceFormat: 'markdown',
        targetFormat: 'html',
        outputName: '../escape.html',
      }),
    ).rejects.toEqual({ code: 'INVALID_OUTPUT_NAME' })
    expect(host).not.toHaveBeenCalled()
  })
})

describe('ProPreviewStudio UI (D04-D23)', () => {
  it('renders document view modes, OFD seal warning, CAD layers/measurements, and album GPS default-off without modals', async () => {
    mockProPreviewHost()
    const { container } = render(
      <ProPreviewStudio session="sess-1" cursor="cur-1" language="zh" />,
    )

    // No modals allowed anywhere
    expect(container.querySelector('[role="dialog"], dialog')).toBeNull()

    // Document preview loaded with OFD/seal warning
    await waitFor(() => {
      expect(screen.getByText('织档 01')).toBeTruthy()
    })
    expect(screen.getByTestId('doc-seal-warning').textContent).toContain(
      '印章显示不代表电子签名验证',
    )

    // Switch PDF/OFD view modes: single -> double -> continuous
    const doubleBtn = screen.getByRole('button', { name: '双页' })
    fireEvent.click(doubleBtn)
    await waitFor(() => {
      expect(doubleBtn.getAttribute('aria-pressed')).toBe('true')
    })
    expect(screen.getByTestId('doc-page-canvas').getAttribute('data-mode')).toBe('double')

    const continuousBtn = screen.getByRole('button', { name: '连续' })
    fireEvent.click(continuousBtn)
    await waitFor(() => {
      expect(continuousBtn.getAttribute('aria-pressed')).toBe('true')
    })

    // Switch document format to OFD and verify seal warning persists
    fireEvent.change(screen.getByLabelText('格式'), { target: { value: 'ofd' } })
    await waitFor(() => {
      expect(host).toHaveBeenCalledWith(
        'pro_preview_document_read',
        expect.objectContaining({ format: 'ofd' }),
      )
    })
    expect(screen.getByTestId('doc-seal-warning').textContent).toContain(
      '印章显示不代表电子签名验证',
    )

    // CAD model/layout space switch, layer visibility, and precise distance/area
    expect(screen.getByTestId('cad-distance-value').textContent).toContain('5.00')
    expect(screen.getByTestId('cad-area-value').textContent).toContain('12.00')
    expect(screen.getByTestId('cad-entity-count').textContent).toContain('4 / 共 4')

    const layoutBtn = screen.getByRole('button', { name: '布局空间' })
    fireEvent.click(layoutBtn)
    await waitFor(() => {
      expect(layoutBtn.getAttribute('aria-pressed')).toBe('true')
    })

    const wallLayerCheckbox = screen.getByLabelText('墙体') as HTMLInputElement
    expect(wallLayerCheckbox.checked).toBe(true)
    fireEvent.click(wallLayerCheckbox)
    await waitFor(() => {
      expect(wallLayerCheckbox.checked).toBe(false)
      expect(screen.getByTestId('cad-entity-count').textContent).toContain('0 / 共 4')
    })

    // Album date grouping + GPS default OFF + explicit opt-in toggle
    expect(screen.getByText('2026-12')).toBeTruthy()
    const gpsToggle = screen.getByLabelText('显示拍摄 GPS 位置信息') as HTMLInputElement
    expect(gpsToggle.checked).toBe(false)
    expect(screen.getByTestId('album-gps-notice').textContent).toContain('GPS 显示默认关闭')
    expect(screen.queryByText('31.23°N, 121.47°E')).toBeNull()

    fireEvent.click(gpsToggle)
    await waitFor(() => {
      expect(gpsToggle.checked).toBe(true)
      expect(screen.getByText('31.23°N, 121.47°E')).toBeTruthy()
    })
  })

  it('shows non-intrusive annotations, source-changed review warning with preserved excerpt, and inline creation', async () => {
    const changedAnnotation: ProAnnotation = {
      ...(fixture.annotation as ProAnnotation),
      id: 'ann-changed',
      text: '原施工图轴线复核',
      needsReview: true,
      excerpt: '原截取：轴线 A-B 净距 4800mm',
    }
    mockProPreviewHost({
      annotations: [fixture.annotation as ProAnnotation, changedAnnotation],
    })
    const onJumpToAnchor = vi.fn()

    const { container } = render(
      <ProPreviewStudio
        session="sess-1"
        cursor="cur-1"
        language="zh"
        initialTab="annotations"
        onJumpToAnchor={onJumpToAnchor}
      />,
    )

    expect(container.querySelector('[role="dialog"], dialog')).toBeNull()

    await waitFor(() => {
      expect(screen.getByText('关键尺寸复核')).toBeTruthy()
    })

    // Verify source-changed warning and preserved excerpt
    const changedItem = screen.getByTestId('annotation-item-ann-changed')
    expect(within(changedItem).getByText('内容已变，需复核')).toBeTruthy()
    expect(changedItem.textContent).toContain('保留原截取')
    expect(changedItem.textContent).toContain('原截取：轴线 A-B 净距 4800mm')

    // Jump back on changed annotation
    fireEvent.click(within(changedItem).getByRole('button', { name: '回跳定位' }))
    expect(onJumpToAnchor).toHaveBeenCalledWith(changedAnnotation)
    expect(screen.getByTestId('annotation-jump-feedback').textContent).toContain('来源已变')

    // Empty submit shows validation error without calling host
    fireEvent.click(screen.getByRole('button', { name: '保存批注' }))
    expect(screen.getByRole('alert').textContent).toContain('请输入批注内容')

    // Inline create annotation succeeds
    fireEvent.change(screen.getByLabelText('批注内容'), {
      target: { value: '新增防火分区复核意见' },
    })
    fireEvent.change(screen.getByLabelText('来源截取文本（可选）'), {
      target: { value: '第 2 层防火墙耐火极限 3.0h' },
    })
    fireEvent.click(screen.getByRole('button', { name: '保存批注' }))

    await waitFor(() => {
      expect(screen.getByText('新增防火分区复核意见')).toBeTruthy()
    })
    expect(screen.getByText('批注已保存到管理数据，原件未修改。')).toBeTruthy()
  })

  it('defaults all four offline OCR and indexing switches to OFF and supports pause/resume controls', async () => {
    mockProPreviewHost()

    render(<ProPreviewStudio session="sess-1" cursor="cur-1" language="zh" initialTab="ocr" />)

    await waitFor(() => {
      expect(host).toHaveBeenCalledWith('pro_preview_ocr_status', {
        version: 1,
        session: 'sess-1',
        cursor: 'cur-1',
      })
    })

    const ocrCheckbox = screen.getByLabelText(/离线 OCR 识别/) as HTMLInputElement
    const officeCheckbox = screen.getByLabelText(/办公与文档正文索引/) as HTMLInputElement
    const archiveCheckbox = screen.getByLabelText(/压缩包内容索引/) as HTMLInputElement
    const snapshotCheckbox = screen.getByLabelText(/历史快照正文索引/) as HTMLInputElement

    expect(ocrCheckbox.checked).toBe(false)
    expect(officeCheckbox.checked).toBe(false)
    expect(archiveCheckbox.checked).toBe(false)
    expect(snapshotCheckbox.checked).toBe(false)
    expect(screen.getByTestId('ocr-state-badge').textContent).toBe('未开启')

    // Explicitly opt in to offline OCR
    fireEvent.click(ocrCheckbox)
    await waitFor(() => {
      expect(ocrCheckbox.checked).toBe(true)
      expect(screen.getByTestId('ocr-state-badge').textContent).toBe('运行中')
    })

    // Pause indexing
    fireEvent.click(screen.getByRole('button', { name: '暂停索引' }))
    await waitFor(() => {
      expect(screen.getByTestId('ocr-state-badge').textContent).toBe('已暂停')
    })

    // Resume indexing
    fireEvent.click(screen.getByRole('button', { name: '继续索引' }))
    await waitFor(() => {
      expect(screen.getByTestId('ocr-state-badge').textContent).toBe('运行中')
    })
  })

  it('renders diff stats and offline conversion save-as-new refusing original overwrite', async () => {
    mockProPreviewHost()

    const { container } = render(
      <ProPreviewStudio
        session="sess-1"
        cursor="cur-1"
        language="zh"
        initialTab="compare"
        sourceFileName="设计说明.md"
      />,
    )

    expect(container.querySelector('[role="dialog"], dialog')).toBeNull()

    // Run comparison
    fireEvent.click(screen.getByRole('button', { name: '开始对比' }))
    await waitFor(() => {
      expect(screen.getByTestId('diff-same-badge').textContent).toBe('存在差异')
    })
    expect(screen.getByTestId('diff-added-lines').textContent).toBe('+1')
    expect(screen.getByTestId('diff-removed-lines').textContent).toBe('-1')
    expect(screen.getByTestId('diff-changed-lines').textContent).toBe('0')

    // Verify original-untouched & signature/layout notices
    expect(screen.getByText(/绝不覆盖原件/)).toBeTruthy()
    expect(screen.getByText(/不保留电子签名验证效力/)).toBeTruthy()

    // Refuse overwriting the original file name
    const outputInput = screen.getByLabelText('另存新文件名')
    fireEvent.change(outputInput, { target: { value: '设计说明.md' } })
    fireEvent.click(screen.getByRole('button', { name: '离线另存为新文件' }))
    expect(screen.getByRole('alert').textContent).toContain('不能与原件同名')

    // Valid new filename saves offline copy
    fireEvent.change(outputInput, { target: { value: '设计说明.html' } })
    fireEvent.click(screen.getByRole('button', { name: '离线另存为新文件' }))
    await waitFor(() => {
      expect(screen.getByTestId('conversion-result').textContent).toContain('设计说明.html')
      expect(screen.getByTestId('conversion-result').textContent).toContain(
        '转换另存为新文件，原件保持不变',
      )
    })
  })

  it('supports keyboard tab navigation and full zh/en language switching', async () => {
    mockProPreviewHost()

    function Wrapper() {
      const [lang, setLang] = useState<ProPreviewLanguage>('zh')
      return (
        <ProPreviewStudio
          session="sess-1"
          cursor="cur-1"
          language={lang}
          onLanguageChange={setLang}
          initialDocumentPreview={fixture.documentPreview as DocumentPreview}
          initialCadInspect={fixture.cadInspect as CadInspect}
          initialAlbumSummary={fixture.albumSummary as AlbumSummary}
          initialOcrStatus={fixture.ocrIndexStatus as OcrIndexStatus}
          initialAnnotations={[fixture.annotation as ProAnnotation]}
        />
      )
    }

    render(<Wrapper />)

    expect(screen.getByRole('heading', { level: 1 }).textContent).toBe('专业预览与离线处理工作台')

    // Keyboard navigation from reader -> annotations via ArrowRight
    const readerTab = screen.getByRole('tab', { name: '文档与图纸阅读' })
    readerTab.focus()
    fireEvent.keyDown(readerTab, { key: 'ArrowRight' })
    const annotationsTab = screen.getByRole('tab', { name: '非侵入批注与回跳' })
    expect(annotationsTab.getAttribute('aria-selected')).toBe('true')

    // Switch language to English
    fireEvent.click(screen.getByTestId('pro-language-toggle'))
    expect(screen.getByRole('heading', { level: 1 }).textContent).toBe(
      'Pro Preview & Offline Processing Studio',
    )
    expect(screen.getByRole('tab', { name: 'Documents & CAD' })).toBeTruthy()
    expect(screen.getByRole('tab', { name: 'Offline OCR & Indexing' })).toBeTruthy()
    expect(screen.getByRole('tab', { name: 'Diff & Offline Convert' })).toBeTruthy()

    // Return to reader tab and verify English seal warning
    fireEvent.click(screen.getByRole('tab', { name: 'Documents & CAD' }))
    expect(screen.getByTestId('doc-seal-warning').textContent).toContain(
      'Seal rendering does not verify electronic signatures',
    )
  })

  it('locks write actions in readOnly mode across annotations, OCR switches, and offline conversion', async () => {
    mockProPreviewHost()

    render(
      <ProPreviewStudio
        session="sess-1"
        cursor="cur-1"
        language="zh"
        readOnly
        initialTab="ocr"
        initialOcrStatus={fixture.ocrIndexStatus as OcrIndexStatus}
        initialAnnotations={[fixture.annotation as ProAnnotation]}
      />,
    )

    expect(screen.getByText(/禁止写入批注、索引配置或转换副本/)).toBeTruthy()
    expect((screen.getByLabelText(/离线 OCR 识别/) as HTMLInputElement).disabled).toBe(true)
    expect((screen.getByRole('button', { name: '暂停索引' }) as HTMLButtonElement).disabled).toBe(
      true,
    )

    fireEvent.click(screen.getByRole('tab', { name: '非侵入批注与回跳' }))
    expect((screen.getByRole('button', { name: '保存批注' }) as HTMLButtonElement).disabled).toBe(
      true,
    )

    fireEvent.click(screen.getByRole('tab', { name: '文件对比与离线转换' }))
    expect(
      (screen.getByRole('button', { name: '离线另存为新文件' }) as HTMLButtonElement).disabled,
    ).toBe(true)
  })
})
