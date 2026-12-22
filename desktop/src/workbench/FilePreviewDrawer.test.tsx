// @vitest-environment jsdom
import { cleanup, fireEvent, render, screen } from '@testing-library/react'
import { afterEach, describe, expect, it, vi } from 'vitest'
import type { HubFilePreviewReply } from '../bridge/hub'
import { FilePreviewDrawer } from './FilePreviewDrawer'

function makePreview(overrides: Partial<HubFilePreviewReply>): HubFilePreviewReply {
  return {
    folderId: 'f1',
    relPath: ['码鸟客户管理服务.xlsx'],
    name: '码鸟客户管理服务.xlsx',
    ext: 'xlsx',
    sizeBytes: 78200,
    modifiedAt: 1743236100,
    kind: 'table',
    mimeType: null,
    streamUrl: null,
    dataUrl: null,
    dataBase64: null,
    text: null,
    language: null,
    lineCount: null,
    pageCount: null,
    pages: [],
    rows: [],
    totalRows: 0,
    sheets: [],
    defaultSheetIndex: 0,
    archiveEntries: [],
    truncated: false,
    warnings: [],
    summary: null,
    ...overrides,
  }
}

describe('FilePreviewDrawer', () => {
  afterEach(() => {
    cleanup()
  })

  it('多工作表 XLSX 自动聚焦含数据的工作表，支持切换工作表且不截断宽行', () => {
    const preview = makePreview({
      defaultSheetIndex: 1,
      rows: [
        ['客户名称', '状态'],
        ['码鸟科技', '服务中', '追加扩展列'],
      ],
      totalRows: 2,
      sheets: [
        {
          name: '数据表',
          rows: [['文本', '单选', '人员', '数字', '日期']],
          totalRows: 1,
          truncated: false,
        },
        {
          name: '客户明细',
          rows: [
            ['客户名称', '状态'],
            ['码鸟科技', '服务中', '追加扩展列'],
          ],
          totalRows: 2,
          truncated: false,
        },
      ],
    })

    render(
      <FilePreviewDrawer
        mode="open"
        targetKind="file"
        folderId="f1"
        folderSummary={null}
        entry={{ name: '码鸟客户管理服务.xlsx', kind: 'file', ext: 'xlsx', sizeBytes: 78200, childCount: null, modifiedAt: 1743236100, relPath: ['码鸟客户管理服务.xlsx'] }}
        preview={preview}
        loading={false}
        error={null}
        language="zh"
        onModeChange={vi.fn()}
      />,
    )

    // 默认选中 defaultSheetIndex=1（客户明细），且渲染超出表头列数的第 3 列
    expect(screen.getByText('码鸟科技')).toBeTruthy()
    expect(screen.getByText('追加扩展列')).toBeTruthy()

    // 切换到仅有表头的第 1 个工作表
    fireEvent.click(screen.getByRole('tab', { name: /数据表/ }))
    expect(screen.getByText('文本')).toBeTruthy()
    expect(screen.getByText(/当前工作表仅有表头，暂无数据行/)).toBeTruthy()
  })
})
