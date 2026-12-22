import { useEffect, useMemo, useState } from 'react'
import {
  AlertTriangle,
  ArrowUp,
  Check,
  Copy,
  ExternalLink,
  FolderOpen,
  LayoutGrid,
  List,
  Maximize2,
  Minimize2,
  Minus,
  PanelRightOpen,
  Plus,
  RotateCcw,
  SlidersHorizontal,
  X,
} from 'lucide-react'
import type { HubDirEntry, HubFilePreviewReply, HubFolderSummaryReply } from '../bridge/hub'
import { FileTypeIcon } from './FileTypeIcon'

export type PreviewDrawerMode = 'closed' | 'open' | 'wide' | 'minimized'

type FilePreviewDrawerProps = {
  mode: PreviewDrawerMode
  targetKind: 'file' | 'folder' | null
  entry: HubDirEntry | null
  folderId: string | null
  folderName?: string
  folderRelPath?: string[]
  preview: HubFilePreviewReply | null
  folderSummary: HubFolderSummaryReply | null
  thumbImages?: Record<string, string>
  loading: boolean
  error: string | null
  language: 'zh' | 'en'
  onModeChange: (mode: PreviewDrawerMode) => void
  onNavigateUp?: () => void
  onSelectEntry?: (folderId: string, entry: HubDirEntry) => void
  onOpenExternal?: () => void
  onRevealFinder?: () => void
  onOpenFolderSuite?: () => void
  onOpenProStudio?: () => void
}

function formatBytes(bytes: number | null | undefined): string {
  if (bytes === null || bytes === undefined) return ''
  if (bytes < 1024) return `${bytes} B`
  if (bytes < 1024 * 1024) return `${(bytes / 1024).toFixed(1)} KB`
  if (bytes < 1024 * 1024 * 1024) return `${(bytes / (1024 * 1024)).toFixed(1)} MB`
  return `${(bytes / (1024 * 1024 * 1024)).toFixed(2)} GB`
}

function formatTimestamp(ts: number | null | undefined): string {
  if (!ts) return ''
  const d = new Date(ts * 1000)
  const pad = (n: number) => String(n).padStart(2, '0')
  return `${d.getFullYear()}/${d.getMonth() + 1}/${d.getDate()} ${pad(d.getHours())}:${pad(d.getMinutes())}`
}

function base64ToBlobUrl(b64: string, mime: string): string {
  const binary = atob(b64)
  const len = binary.length
  const bytes = new Uint8Array(len)
  for (let i = 0; i < len; i++) {
    bytes[i] = binary.charCodeAt(i)
  }
  const blob = new Blob([bytes], { type: mime })
  return URL.createObjectURL(blob)
}

function categoryMeta(cat: string, isZh: boolean): { label: string; sampleName: string; ext: string } {
  switch (cat) {
    case 'image':
      return { label: isZh ? '图片' : 'Images', sampleName: 'a.png', ext: 'png' }
    case 'pdf':
      return { label: 'PDF', sampleName: 'a.pdf', ext: 'pdf' }
    case 'document':
      return { label: isZh ? '文档' : 'Docs', sampleName: 'a.docx', ext: 'docx' }
    case 'spreadsheet':
      return { label: isZh ? '表格' : 'Sheets', sampleName: 'a.xlsx', ext: 'xlsx' }
    case 'presentation':
      return { label: isZh ? '演示' : 'Slides', sampleName: 'a.pptx', ext: 'pptx' }
    case 'cad':
      return { label: 'CAD', sampleName: 'a.dwg', ext: 'dwg' }
    case 'video':
      return { label: isZh ? '视频' : 'Video', sampleName: 'a.mp4', ext: 'mp4' }
    case 'audio':
      return { label: isZh ? '音频' : 'Audio', sampleName: 'a.mp3', ext: 'mp3' }
    case 'archive':
      return { label: isZh ? '压缩包' : 'Archives', sampleName: 'a.zip', ext: 'zip' }
    case 'code':
      return { label: isZh ? '代码' : 'Code', sampleName: 'a.json', ext: 'json' }
    default:
      return { label: isZh ? '其他' : 'Other', sampleName: 'a.bin', ext: '' }
  }
}

/** 安全的纯 React Markdown 渲染（不注入任何原始 HTML，避免 XSS）。 */
function SafeMarkdownView({ content }: { content: string }) {
  const blocks = useMemo(() => {
    const lines = content.split(/\r?\n/)
    const result: Array<
      | { type: 'heading'; level: number; text: string }
      | { type: 'code'; lang: string; text: string }
      | { type: 'quote'; text: string }
      | { type: 'list'; items: string[] }
      | { type: 'hr' }
      | { type: 'p'; text: string }
    > = []
    let i = 0
    while (i < lines.length) {
      const line = lines[i]!
      const trimmed = line.trim()
      if (!trimmed) {
        i++
        continue
      }
      if (trimmed.startsWith('```')) {
        const lang = trimmed.slice(3).trim()
        const codeLines: string[] = []
        i++
        while (i < lines.length && !lines[i]!.trim().startsWith('```')) {
          codeLines.push(lines[i]!)
          i++
        }
        i++
        result.push({ type: 'code', lang, text: codeLines.join('\n') })
        continue
      }
      const h = trimmed.match(/^(#{1,4})\s+(.+)$/)
      if (h) {
        result.push({ type: 'heading', level: h[1]!.length, text: h[2]! })
        i++
        continue
      }
      if (/^[-*_]{3,}$/.test(trimmed)) {
        result.push({ type: 'hr' })
        i++
        continue
      }
      if (trimmed.startsWith('> ')) {
        const qLines: string[] = []
        while (i < lines.length && lines[i]!.trim().startsWith('>')) {
          qLines.push(lines[i]!.trim().replace(/^>\s?/, ''))
          i++
        }
        result.push({ type: 'quote', text: qLines.join('\n') })
        continue
      }
      if (/^([-*+]|\d+\.)\s+/.test(trimmed)) {
        const items: string[] = []
        while (i < lines.length && /^([-*+]|\d+\.)\s+/.test(lines[i]!.trim())) {
          items.push(lines[i]!.trim().replace(/^([-*+]|\d+\.)\s+/, ''))
          i++
        }
        result.push({ type: 'list', items })
        continue
      }
      const pLines: string[] = [line]
      i++
      while (
        i < lines.length &&
        lines[i]!.trim() !== '' &&
        !lines[i]!.trim().startsWith('#') &&
        !lines[i]!.trim().startsWith('```') &&
        !lines[i]!.trim().startsWith('>') &&
        !/^([-*+]|\d+\.)\s+/.test(lines[i]!.trim())
      ) {
        pLines.push(lines[i]!)
        i++
      }
      result.push({ type: 'p', text: pLines.join('\n') })
    }
    return result
  }, [content])

  return (
    <div className="hub-preview-md">
      {blocks.map((block, idx) => {
        if (block.type === 'heading') {
          const Tag = (`h${Math.min(4, Math.max(1, block.level))}`) as 'h1' | 'h2' | 'h3' | 'h4'
          return <Tag key={idx}>{block.text}</Tag>
        }
        if (block.type === 'code') {
          return (
            <pre key={idx} className="hub-preview-code-block">
              <code>{block.text}</code>
            </pre>
          )
        }
        if (block.type === 'quote') {
          return <blockquote key={idx}>{block.text}</blockquote>
        }
        if (block.type === 'list') {
          return (
            <ul key={idx}>
              {block.items.map((item, j) => (
                <li key={j}>{item}</li>
              ))}
            </ul>
          )
        }
        if (block.type === 'hr') {
          return <hr key={idx} />
        }
        return <p key={idx}>{block.text}</p>
      })}
    </div>
  )
}

export function FilePreviewDrawer({
  mode,
  targetKind,
  entry,
  folderId,
  folderName,
  folderRelPath,
  preview,
  folderSummary,
  thumbImages = {},
  loading,
  error,
  language,
  onModeChange,
  onNavigateUp,
  onSelectEntry,
  onOpenExternal,
  onRevealFinder,
  onOpenFolderSuite,
  onOpenProStudio,
}: FilePreviewDrawerProps) {
  const isZh = language === 'zh'
  const [imgZoom, setImgZoom] = useState(1)
  const [copied, setCopied] = useState(false)
  const [mdRawMode, setMdRawMode] = useState(false)
  const [folderViewMode, setFolderViewMode] = useState<'grid' | 'list'>('grid')
  const [mediaLoadError, setMediaLoadError] = useState(false)
  const [activeSheetIdx, setActiveSheetIdx] = useState(0)

  useEffect(() => {
    setImgZoom(1)
    setCopied(false)
    setMdRawMode(false)
    setMediaLoadError(false)
    setActiveSheetIdx(preview?.defaultSheetIndex ?? 0)
  }, [entry?.relPath.join('/'), preview?.name, preview?.streamUrl, preview?.defaultSheetIndex, folderSummary?.relPath.join('/')])

  // Fallback Blob URL when streamUrl is not provided (e.g. legacy mock tests)
  const blobUrl = useMemo(() => {
    if (targetKind !== 'file' || preview?.streamUrl || !preview?.dataBase64 || !preview.mimeType) return null
    try {
      return base64ToBlobUrl(preview.dataBase64, preview.mimeType)
    } catch {
      return null
    }
  }, [targetKind, preview?.streamUrl, preview?.dataBase64, preview?.mimeType])

  const mediaSrc = preview?.streamUrl ?? blobUrl
  const imageSrc = preview?.streamUrl ?? preview?.dataUrl

  useEffect(() => {
    return () => {
      if (blobUrl) URL.revokeObjectURL(blobUrl)
    }
  }, [blobUrl])

  if (mode === 'closed') return null

  const isFolder = targetKind === 'folder'
  const displayName = isFolder
    ? (folderSummary?.name ?? folderName ?? (isZh ? '文件夹' : 'Folder'))
    : (preview?.name ?? entry?.name ?? (isZh ? '预览' : 'Preview'))
  const displayExt = isFolder ? '' : (preview?.ext ?? entry?.ext ?? '').toUpperCase()
  const displaySize = formatBytes(preview?.sizeBytes ?? entry?.sizeBytes)
  const displayTime = formatTimestamp(preview?.modifiedAt ?? entry?.modifiedAt)
  const canNavigateUp =
    !!onNavigateUp &&
    (targetKind === 'file' || (targetKind === 'folder' && (folderRelPath?.length ?? folderSummary?.relPath.length ?? 0) > 0))

  // Minimized non-intrusive floating pill at bottom-right
  if (mode === 'minimized') {
    return (
      <div className="hub-preview-minimized-pill" role="region" aria-label={isZh ? '已收起预览' : 'Minimized preview'}>
        <FileTypeIcon
          kind={isFolder ? 'folder' : 'file'}
          name={displayName}
          ext={isFolder ? undefined : (entry?.ext ?? preview?.ext)}
          size={18}
        />
        <button
          type="button"
          className="hub-preview-pill-expand"
          onClick={() => onModeChange('open')}
          title={isZh ? '展开预览面板 (Space)' : 'Expand preview'}
        >
          <span className="hub-preview-pill-name">{displayName}</span>
          <span className="hub-preview-pill-badge">{isZh ? '展开预览' : 'Expand'}</span>
          <PanelRightOpen size={14} />
        </button>
        <button
          type="button"
          className="hub-icon-btn"
          aria-label={isZh ? '关闭预览' : 'Close preview'}
          title={isZh ? '关闭预览' : 'Close'}
          onClick={() => onModeChange('closed')}
        >
          <X size={13} />
        </button>
      </div>
    )
  }

  const metaParts = isFolder
    ? [
        isZh ? '文件夹' : 'Folder',
        folderRelPath && folderRelPath.length > 0 ? folderRelPath.join(' / ') : '',
      ].filter(Boolean)
    : [
        displayExt || (isZh ? '文件' : 'FILE'),
        displaySize,
        displayTime,
        preview?.pageCount ? (isZh ? `${preview.pageCount} 页` : `${preview.pageCount} pages`) : '',
        preview?.totalRows ? (isZh ? `${preview.totalRows} 行` : `${preview.totalRows} rows`) : '',
        preview?.summary && preview.kind === 'cad' ? preview.summary : '',
      ].filter(Boolean)

  const handleCopyText = () => {
    const content = preview?.text ?? preview?.pages.map(p => p.text).join('\n\n')
    if (!content) return
    void navigator.clipboard?.writeText(content).then(() => {
      setCopied(true)
      setTimeout(() => setCopied(false), 1800)
    })
  }

  return (
    <aside
      className={`hub-preview-drawer ${mode === 'wide' ? 'hub-preview-drawer--wide' : ''}`}
      aria-label={isZh ? '文件与文件夹预览面板' : 'File & folder preview panel'}
    >
      {/* 顶栏：↑ 返回上级 + 彩色图标 + 名称/元信息 + 操作按钮 */}
      <header className="hub-preview-header">
        <div className="hub-preview-title-wrap">
          {canNavigateUp && (
            <button
              type="button"
              className="hub-icon-btn"
              title={targetKind === 'file' ? (isZh ? '返回所在文件夹' : 'Back to parent folder') : (isZh ? '返回上一级文件夹' : 'Up one folder')}
              aria-label={isZh ? '返回上一级' : 'Up'}
              onClick={onNavigateUp}
            >
              <ArrowUp size={15} />
            </button>
          )}
          <FileTypeIcon
            kind={isFolder ? 'folder' : 'file'}
            name={displayName}
            ext={isFolder ? undefined : (entry?.ext ?? preview?.ext)}
            size={24}
          />
          <div className="hub-preview-title-meta">
            <strong className="hub-preview-filename" title={displayName}>{displayName}</strong>
            <span className="hub-preview-submeta">{metaParts.join(' · ')}</span>
          </div>
        </div>
        <div className="hub-preview-header-actions">
          {!isFolder && onOpenExternal && entry && (
            <button
              type="button"
              className="hub-btn hub-btn--sm"
              title={isZh ? '用本机默认应用打开' : 'Open with default app'}
              onClick={onOpenExternal}
            >
              <ExternalLink size={13} />
              <span>{isZh ? '打开' : 'Open'}</span>
            </button>
          )}
          {onRevealFinder && (entry || folderId) && (
            <button
              type="button"
              className="hub-icon-btn"
              title={isZh ? '在访达中显示' : 'Reveal in Finder'}
              aria-label={isZh ? '在访达中显示' : 'Reveal in Finder'}
              onClick={onRevealFinder}
            >
              <FolderOpen size={14} />
            </button>
          )}
          <button
            type="button"
            className="hub-icon-btn"
            title={isZh ? '缩小到右下角（不遮挡画布）' : 'Minimize preview'}
            aria-label={isZh ? '缩小预览' : 'Minimize preview'}
            onClick={() => onModeChange('minimized')}
          >
            <Minimize2 size={14} />
          </button>
          <button
            type="button"
            className="hub-icon-btn"
            title={mode === 'wide' ? (isZh ? '还原侧栏宽度' : 'Restore width') : (isZh ? '宽屏展开预览' : 'Expand wide')}
            aria-label={mode === 'wide' ? (isZh ? '还原宽度' : 'Restore width') : (isZh ? '宽屏预览' : 'Wide preview')}
            onClick={() => onModeChange(mode === 'wide' ? 'open' : 'wide')}
          >
            <Maximize2 size={14} />
          </button>
          <button
            type="button"
            className="hub-icon-btn"
            title={isZh ? '关闭预览' : 'Close preview'}
            aria-label={isZh ? '关闭预览' : 'Close preview'}
            onClick={() => onModeChange('closed')}
          >
            <X size={14} />
          </button>
        </div>
      </header>

      {/* 文件预览次级工具条 */}
      {!isFolder && entry && (
        <div className="hub-preview-subbar">
          {(preview?.kind === 'image' || preview?.kind === 'cad') && (
            <div className="hub-preview-zoom-group">
              <button
                type="button"
                className="hub-icon-btn"
                title={isZh ? '缩小' : 'Zoom out'}
                onClick={() => setImgZoom(z => Math.max(0.25, Number((z - 0.2).toFixed(2))))}
              >
                <Minus size={13} />
              </button>
              <span className="hub-num" style={{ fontSize: 12, minWidth: 42, textAlign: 'center' }}>
                {Math.round(imgZoom * 100)}%
              </span>
              <button
                type="button"
                className="hub-icon-btn"
                title={isZh ? '放大' : 'Zoom in'}
                onClick={() => setImgZoom(z => Math.min(3, Number((z + 0.2).toFixed(2))))}
              >
                <Plus size={13} />
              </button>
              <button
                type="button"
                className="hub-icon-btn"
                title={isZh ? '适应窗口' : 'Reset zoom'}
                onClick={() => setImgZoom(1)}
              >
                <RotateCcw size={12} />
              </button>
            </div>
          )}
          {preview?.kind === 'markdown' && (
            <div className="hub-seg" style={{ height: 26 }}>
              <button
                type="button"
                className={!mdRawMode ? 'hub-seg-active' : ''}
                onClick={() => setMdRawMode(false)}
              >
                {isZh ? '阅读视图' : 'Formatted'}
              </button>
              <button
                type="button"
                className={mdRawMode ? 'hub-seg-active' : ''}
                onClick={() => setMdRawMode(true)}
              >
                {isZh ? '源码' : 'Source'}
              </button>
            </div>
          )}
          {(preview?.kind === 'text' || preview?.kind === 'markdown' || preview?.kind === 'document') && (
            <button type="button" className="hub-btn hub-btn--ghost hub-btn--sm" onClick={handleCopyText}>
              {copied ? <Check size={13} /> : <Copy size={13} />}
              <span>{copied ? (isZh ? '已复制' : 'Copied') : (isZh ? '复制文本' : 'Copy')}</span>
            </button>
          )}
          <div style={{ marginLeft: 'auto', display: 'inline-flex', alignItems: 'center', gap: 6 }}>
            {onOpenFolderSuite && (
              <button
                type="button"
                className="hub-btn hub-btn--ghost hub-btn--sm"
                onClick={onOpenFolderSuite}
                title={isZh ? '打开版本组、C04 快照与 C06 批量改名预演' : 'Versions, Snapshots & Rename'}
              >
                <SlidersHorizontal size={12} />
                <span>{isZh ? '版本组 / 快照' : 'Versions / Snapshots'}</span>
              </button>
            )}
            {onOpenProStudio && (
              <button
                type="button"
                className="hub-btn hub-btn--ghost hub-btn--sm"
                onClick={onOpenProStudio}
                title={isZh ? '打开高级批注、对比与离线转换工具' : 'Annotations & Compare Studio'}
              >
                <span>{isZh ? '批注与对比' : 'Annotate / Diff'}</span>
              </button>
            )}
          </div>
        </div>
      )}

      {/* 警告条（仅文件预览） */}
      {!isFolder && preview?.warnings && preview.warnings.length > 0 && (
        <div className="hub-preview-warning" role="status">
          <AlertTriangle size={14} />
          <span>{preview.warnings.join(' · ')}</span>
        </div>
      )}

      {/* 正文渲染区 */}
      <div className="hub-preview-body">
        {!targetKind ? (
          <div className="hub-preview-empty">
            <FileTypeIcon kind="folder" name="folder" size={56} />
            <p>{isZh ? '点击画布或左侧目录中的任意文件夹或文件即可在此预览' : 'Click any folder or file to preview it here'}</p>
            <span className="hub-preview-hint">
              {isZh ? '文件夹展示概览统计与缩略内容，文件支持图片、PDF、Markdown、表格、代码、Office/OFD、CAD 与音视频' : 'Folders show stats & browsable contents; files open built-in viewers'}
            </span>
          </div>
        ) : loading ? (
          <div className="hub-preview-empty">
            <p>{isZh ? '正在读取本地内容…' : 'Loading local content…'}</p>
          </div>
        ) : error ? (
          <div className="hub-preview-empty">
            <AlertTriangle size={28} style={{ color: 'var(--warning)' }} />
            <p>{error}</p>
            {onOpenExternal && !isFolder && (
              <button type="button" className="hub-btn hub-btn--primary hub-btn--sm" onClick={onOpenExternal}>
                <ExternalLink size={13} />
                <span>{isZh ? '使用本机应用打开' : 'Open externally'}</span>
              </button>
            )}
          </div>
        ) : isFolder && folderSummary ? (
          /* ==================== 案序风格：文件夹浏览预览模块 ==================== */
          <div className="hub-fp-scroll">
            {/* 3 张统计 KPI 卡：子文件夹 / 文件 / 最近修改 */}
            <div className="hub-fp-stats">
              <div className="hub-fp-stat-card">
                <span className="hub-fp-stat-label">{isZh ? '子文件夹' : 'Subfolders'}</span>
                <strong className="hub-fp-stat-val hub-num">{folderSummary.directFolderCount}</strong>
              </div>
              <div className="hub-fp-stat-card">
                <span className="hub-fp-stat-label">{isZh ? '文件' : 'Files'}</span>
                <strong className="hub-fp-stat-val hub-num">{folderSummary.directFileCount}</strong>
              </div>
              <div className="hub-fp-stat-card">
                <span className="hub-fp-stat-label">{isZh ? '最近修改' : 'Last modified'}</span>
                <strong className="hub-fp-stat-time hub-num">
                  {formatTimestamp(folderSummary.modifiedAt) || '—'}
                </strong>
              </div>
            </div>

            {/* 文件类型分布徽章（图片 5 / PDF 1 / ...） */}
            {folderSummary.typeCounts.length > 0 && (
              <div className="hub-fp-chips">
                {folderSummary.typeCounts.map(tc => {
                  const meta = categoryMeta(tc.category, isZh)
                  return (
                    <span key={tc.category} className="hub-fp-chip">
                      <FileTypeIcon kind="file" name={meta.sampleName} ext={meta.ext} size={14} />
                      <span>{meta.label}</span>
                      <strong className="hub-num">{tc.count}</strong>
                    </span>
                  )
                })}
              </div>
            )}

            {/* 最近改动 & 含子文件夹总计 */}
            <div className="hub-fp-activity">
              <div className="hub-fp-activity-left">
                <span className="hub-fp-activity-title">{isZh ? '最近改动' : 'Recent changes'}</span>
                <span className="hub-fp-activity-desc">
                  {folderSummary.recent14dCount > 0
                    ? (isZh ? `14 天内有 ${folderSummary.recent14dCount} 个文件变动` : `${folderSummary.recent14dCount} files changed in 14d`)
                    : (isZh ? '14 天内没有改动' : 'No changes in 14 days')}
                </span>
              </div>
              <span className="hub-fp-activity-right hub-num">
                {isZh
                  ? `含子文件夹共 ${folderSummary.recursiveFileCount}${folderSummary.recursiveTruncated ? '+' : ''} 个文件 · ${formatBytes(folderSummary.recursiveTotalBytes)}`
                  : `${folderSummary.recursiveFileCount}${folderSummary.recursiveTruncated ? '+' : ''} files · ${formatBytes(folderSummary.recursiveTotalBytes)}`}
              </span>
            </div>

            {/* 内容区：缩略图网格 / 列表切换 */}
            <div className="hub-fp-content-head">
              <span>{isZh ? '内容' : 'Contents'}</span>
              <div className="hub-fp-view-toggle" role="group" aria-label={isZh ? '内容显示方式' : 'Content view'}>
                <button
                  type="button"
                  className={folderViewMode === 'grid' ? 'is-active' : ''}
                  aria-pressed={folderViewMode === 'grid'}
                  title={isZh ? '缩略图网格' : 'Grid'}
                  onClick={() => setFolderViewMode('grid')}
                >
                  <LayoutGrid size={14} />
                </button>
                <button
                  type="button"
                  className={folderViewMode === 'list' ? 'is-active' : ''}
                  aria-pressed={folderViewMode === 'list'}
                  title={isZh ? '紧凑列表' : 'List'}
                  onClick={() => setFolderViewMode('list')}
                >
                  <List size={14} />
                </button>
                {onOpenFolderSuite && (
                  <button
                    type="button"
                    title={isZh ? '版本组 / C04 快照 / C06 改名' : 'Versions / Snapshots'}
                    onClick={onOpenFolderSuite}
                  >
                    <SlidersHorizontal size={13} />
                  </button>
                )}
              </div>
            </div>

            {folderSummary.entries.length === 0 ? (
              <div className="hub-preview-empty" style={{ padding: '28px 16px' }}>
                <p>{isZh ? '当前文件夹为空' : 'This folder is empty'}</p>
              </div>
            ) : folderViewMode === 'grid' ? (
              <div className="hub-fp-grid">
                {folderSummary.entries.map(item => {
                  const thumbKey = `${folderSummary.folderId}::${item.relPath.join('/')}`
                  const thumbUrl = item.kind === 'file' ? thumbImages[thumbKey] : undefined
                  const ts = formatTimestamp(item.modifiedAt)
                  return (
                    <button
                      key={item.relPath.join('/')}
                      type="button"
                      className="hub-fp-tile"
                      title={item.name}
                      onClick={() => onSelectEntry?.(folderSummary.folderId, item)}
                    >
                      <span className="hub-fp-tile-icon">
                        {thumbUrl ? (
                          <img src={thumbUrl} alt="" className="hub-fp-tile-img" />
                        ) : (
                          <FileTypeIcon kind={item.kind} name={item.name} ext={item.ext} size={48} />
                        )}
                      </span>
                      <span className="hub-fp-tile-name">{item.name}</span>
                      {ts && <span className="hub-fp-tile-time hub-num">{ts}</span>}
                    </button>
                  )
                })}
              </div>
            ) : (
              <div className="hub-fp-list">
                {folderSummary.entries.map(item => (
                  <button
                    key={item.relPath.join('/')}
                    type="button"
                    className="hub-fp-list-row"
                    title={item.name}
                    onClick={() => onSelectEntry?.(folderSummary.folderId, item)}
                  >
                    <FileTypeIcon kind={item.kind} name={item.name} ext={item.ext} size={18} />
                    <span className="hub-fp-list-name">{item.name}</span>
                    <span className="hub-fp-list-meta hub-num">
                      {item.kind === 'folder'
                        ? (item.childCount !== null ? `${item.childCount} 项` : (isZh ? '文件夹' : 'Folder'))
                        : formatBytes(item.sizeBytes)}
                    </span>
                    <span className="hub-fp-list-time hub-num">{formatTimestamp(item.modifiedAt)}</span>
                  </button>
                ))}
              </div>
            )}
          </div>
        ) : !preview ? null : preview.kind === 'image' && imageSrc ? (
          mediaLoadError ? (
            <div className="hub-preview-empty">
              <FileTypeIcon kind="file" name={preview.name} ext={preview.ext} size={64} />
              <strong>{preview.name}</strong>
              <p>{isZh ? '该图片编码格式暂无法在内置视图解码，请点击下方用本机「预览」打开。' : 'Unable to decode this image inline.'}</p>
              {onOpenExternal && (
                <button type="button" className="hub-btn hub-btn--primary hub-btn--sm" onClick={onOpenExternal}>
                  <ExternalLink size={13} />
                  <span>{isZh ? '用本机应用打开' : 'Open externally'}</span>
                </button>
              )}
            </div>
          ) : (
            <div className="hub-preview-image-stage">
              <img
                src={imageSrc}
                alt={preview.name}
                onError={() => setMediaLoadError(true)}
                style={{
                  transform: imgZoom === 1 ? undefined : `scale(${imgZoom})`,
                  transformOrigin: 'center center',
                }}
              />
            </div>
          )
        ) : preview.kind === 'cad' && preview.dataUrl ? (
          <div className="hub-preview-image-stage hub-preview-cad-stage">
            <img
              src={preview.dataUrl}
              alt={preview.name}
              style={{
                transform: imgZoom === 1 ? undefined : `scale(${imgZoom})`,
                transformOrigin: 'center center',
              }}
            />
          </div>
        ) : preview.kind === 'pdf' && mediaSrc ? (
          <iframe
            key={mediaSrc}
            className="hub-preview-pdf-frame"
            src={mediaSrc}
            title={preview.name}
          />
        ) : preview.kind === 'audio' && mediaSrc ? (
          mediaLoadError ? (
            <div className="hub-preview-empty">
              <FileTypeIcon kind="file" name={preview.name} ext={preview.ext} size={64} />
              <strong>{preview.name}</strong>
              <p>{isZh ? '当前音频编码暂不支持内置播放，请点击下方用本机播放器打开。' : 'Unsupported audio codec for inline playback.'}</p>
              {onOpenExternal && (
                <button type="button" className="hub-btn hub-btn--primary hub-btn--sm" onClick={onOpenExternal}>
                  <ExternalLink size={13} />
                  <span>{isZh ? '用本机播放器打开' : 'Open externally'}</span>
                </button>
              )}
            </div>
          ) : (
            <div className="hub-preview-media-stage">
              <FileTypeIcon kind="file" name={preview.name} ext={preview.ext} size={64} />
              <strong>{preview.name}</strong>
              <audio
                key={mediaSrc}
                controls
                preload="metadata"
                src={mediaSrc}
                onError={() => setMediaLoadError(true)}
                style={{ width: '100%', maxWidth: 420 }}
              />
            </div>
          )
        ) : preview.kind === 'video' && mediaSrc ? (
          mediaLoadError ? (
            <div className="hub-preview-empty">
              <FileTypeIcon kind="file" name={preview.name} ext={preview.ext} size={64} />
              <strong>{preview.name}</strong>
              <p>{isZh ? '当前视频编码（如非 H.264/HEVC 封装）暂不支持内置播放，请点击下方用系统播放器打开。' : 'Unsupported video codec for inline playback.'}</p>
              {onOpenExternal && (
                <button type="button" className="hub-btn hub-btn--primary hub-btn--sm" onClick={onOpenExternal}>
                  <ExternalLink size={13} />
                  <span>{isZh ? '用本机播放器打开' : 'Open externally'}</span>
                </button>
              )}
            </div>
          ) : (
            <div className="hub-preview-media-stage">
              <video
                key={mediaSrc}
                controls
                playsInline
                preload="metadata"
                src={mediaSrc}
                onError={() => setMediaLoadError(true)}
                className="hub-preview-video"
              />
            </div>
          )
        ) : preview.kind === 'archive' ? (
          <div className="hub-fp-scroll">
            <div className="hub-fp-content-head">
              <span>{isZh ? `压缩包内含 ${preview.totalRows ?? preview.archiveEntries.length} 项（只读浏览，不解压）` : `${preview.totalRows ?? preview.archiveEntries.length} entries inside archive`}</span>
            </div>
            <div className="hub-fp-list">
              {preview.archiveEntries.map((item, idx) => (
                <div key={`${item.path}-${idx}`} className="hub-fp-list-row" style={{ cursor: 'default' }}>
                  <FileTypeIcon kind={item.isDir ? 'folder' : 'file'} name={item.path} size={18} />
                  <span className="hub-fp-list-name" title={item.path}>{item.path}</span>
                  <span className="hub-fp-list-meta hub-num">
                    {item.isDir ? (isZh ? '目录' : 'Dir') : formatBytes(item.sizeBytes)}
                  </span>
                </div>
              ))}
            </div>
            {preview.truncated && (
              <div className="hub-preview-trunc-note">
                {isZh ? '仅展示前 200 项，完整内容请用系统归档工具打开。' : 'Showing first 200 entries.'}
              </div>
            )}
          </div>
        ) : preview.kind === 'table' && (preview.rows.length > 0 || (preview.sheets && preview.sheets.length > 0)) ? (
          (() => {
            const sheets = preview.sheets ?? []
            const activeSheet = sheets.length > 0 ? (sheets[activeSheetIdx] ?? sheets[0]) : null
            const activeRows = activeSheet ? activeSheet.rows : preview.rows
            const activeTruncated = activeSheet ? activeSheet.truncated : preview.truncated
            const colCount = Math.max(
              1,
              ...activeRows.map(r => r.length),
            )
            const headerRow = activeRows[0] ?? []
            const dataRows = activeRows.slice(1)
            return (
              <div className="hub-preview-table-shell">
                {sheets.length > 1 && (
                  <div
                    className="hub-preview-sheet-tabs"
                    role="tablist"
                    aria-label={isZh ? '工作表切换' : 'Worksheet tabs'}
                  >
                    {sheets.map((sheet, idx) => {
                      const isActive = idx === (activeSheet ? sheets.indexOf(activeSheet) : 0)
                      const dataCount = Math.max(0, sheet.totalRows - 1)
                      return (
                        <button
                          key={`${sheet.name}-${idx}`}
                          type="button"
                          role="tab"
                          aria-selected={isActive}
                          className={`hub-preview-sheet-tab ${isActive ? 'is-active' : ''}`}
                          onClick={() => setActiveSheetIdx(idx)}
                        >
                          <span>{sheet.name}</span>
                          <span className="hub-preview-sheet-count hub-num">{dataCount}</span>
                        </button>
                      )
                    })}
                  </div>
                )}
                <div className="hub-preview-table-wrap">
                  {activeRows.length > 0 ? (
                    <>
                      <table className="hub-preview-table">
                        <thead>
                          <tr>
                            <th className="hub-preview-rownum">#</th>
                            {Array.from({ length: colCount }, (_, ci) => {
                              const label = headerRow[ci] || `列 ${ci + 1}`
                              return (
                                <th key={ci} title={label}>{label}</th>
                              )
                            })}
                          </tr>
                        </thead>
                        <tbody>
                          {dataRows.map((row, ri) => (
                            <tr key={ri}>
                              <td className="hub-preview-rownum">{ri + 1}</td>
                              {Array.from({ length: colCount }, (_, ci) => {
                                const val = row[ci] ?? ''
                                return (
                                  <td key={ci} title={val}>{val}</td>
                                )
                              })}
                            </tr>
                          ))}
                        </tbody>
                      </table>
                      {dataRows.length === 0 && (
                        <div className="hub-preview-trunc-note">
                          {isZh
                            ? '当前工作表仅有表头，暂无数据行。'
                            : 'This worksheet only contains a header row with no data rows.'}
                        </div>
                      )}
                      {activeTruncated && (
                        <div className="hub-preview-trunc-note">
                          {isZh ? '仅展示前 300 行预览，完整数据请点击上方「打开」查看。' : 'Showing first 300 rows.'}
                        </div>
                      )}
                    </>
                  ) : (
                    <div className="hub-preview-trunc-note">
                      {isZh ? '当前工作表为空。' : 'This worksheet is empty.'}
                    </div>
                  )}
                </div>
              </div>
            )
          })()
        ) : preview.kind === 'markdown' && preview.text !== null ? (
          <div className="hub-preview-doc-scroll">
            {mdRawMode ? (
              <pre className="hub-preview-text-pre">{preview.text}</pre>
            ) : (
              <SafeMarkdownView content={preview.text} />
            )}
            {preview.truncated && (
              <div className="hub-preview-trunc-note">
                {isZh ? '文件内容超过 512 KB，当前仅展示前段内容。' : 'Truncated to first 512 KB.'}
              </div>
            )}
          </div>
        ) : preview.kind === 'text' && preview.text !== null ? (
          <div className="hub-preview-doc-scroll">
            <pre className="hub-preview-text-pre">{preview.text}</pre>
            {preview.truncated && (
              <div className="hub-preview-trunc-note">
                {isZh ? '文件内容超过 512 KB，当前仅展示前段内容。' : 'Truncated to first 512 KB.'}
              </div>
            )}
          </div>
        ) : preview.kind === 'document' && preview.pages.length > 0 ? (
          <div className="hub-preview-doc-scroll">
            {preview.pages.map(page => (
              <section key={page.page} className="hub-preview-doc-page">
                <div className="hub-preview-doc-page-head">
                  {isZh ? `第 ${page.page} 页` : `Page ${page.page}`}
                </div>
                <pre className="hub-preview-doc-page-text">{page.text}</pre>
              </section>
            ))}
          </div>
        ) : (
          <div className="hub-preview-empty">
            <FileTypeIcon kind="file" name={preview.name} ext={preview.ext} size={64} />
            <strong>{preview.name}</strong>
            <p>{preview.summary ?? (isZh ? '暂不支持该格式的内置预览。' : 'Built-in preview is not available for this format.')}</p>
            <div style={{ display: 'flex', gap: 8 }}>
              {onOpenExternal && (
                <button type="button" className="hub-btn hub-btn--primary hub-btn--sm" onClick={onOpenExternal}>
                  <ExternalLink size={13} />
                  <span>{isZh ? '用本机应用打开' : 'Open file'}</span>
                </button>
              )}
              {onRevealFinder && (
                <button type="button" className="hub-btn hub-btn--sm" onClick={onRevealFinder}>
                  <FolderOpen size={13} />
                  <span>{isZh ? '在访达中显示' : 'Reveal in Finder'}</span>
                </button>
              )}
            </div>
          </div>
        )}
      </div>
    </aside>
  )
}
