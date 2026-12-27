import { useState } from 'react'
import { ChevronLeft, ChevronRight, RefreshCw } from 'lucide-react'
import { folderPageSize, type Count, type FolderPage, type GroupBy, type PageOptions } from '../bridge/hubFolderPage'
import './folderPages.css'

const modes: [GroupBy, string, string][] = [
  ['none', '不分组', 'No grouping'], ['type', '按类型', 'By type'], ['date', '按月份', 'By month'],
  ['tag', '按标签', 'By tag'], ['version', '按版本', 'By version'],
]
const labels: Record<string, string> = {
  image: 'Images', pdf: 'PDF', document: 'Documents', spreadsheet: 'Spreadsheets', presentation: 'Slides',
  cad: 'CAD', video: 'Video', audio: 'Audio', archive: 'Archives', code: 'Code', other: 'Other',
  folder: 'Folders', unknown: 'Unknown date', untagged: 'Untagged', ungrouped: 'Ungrouped',
  review: 'In review', draft: 'Draft', final: 'Final',
}
type Props = {
  page?: FolderPage
  name: string
  zh: boolean
  open: boolean
  loading: boolean
  child?: boolean
  list?: boolean
  read: (options: PageOptions) => void
  showList: () => void
}

function PageRange({ zh, loading, offset, total, jump }: {
  zh: boolean; loading: boolean; offset: number; total: number; jump: (offset: number) => void
}) {
  const [editing, setEditing] = useState(false)
  const pages = Math.ceil(total / folderPageSize)
  const range = `${offset + 1}–${Math.min(offset + folderPageSize, total)} / ${total}`
  if (pages <= 2) return <span>{range}</span>
  const title = zh ? '跳转到页' : 'Jump to page'
  if (!editing) return <button type="button" className="hub-page-range" disabled={loading}
    aria-label={title} title={title} onClick={() => setEditing(true)}>{range}</button>
  return <span>
    <input autoFocus aria-label={zh ? '页码' : 'Page number'} type="number" min={1} max={pages}
      defaultValue={offset / folderPageSize + 1} onFocus={e => e.target.select()} onBlur={() => setEditing(false)}
      onKeyDown={e => {
        e.stopPropagation()
        if (e.key === 'Escape') setEditing(false)
        if (e.key !== 'Enter' || e.nativeEvent.isComposing) return
        e.preventDefault()
        const value = e.currentTarget.valueAsNumber
        if (!Number.isInteger(value) || value < 1 || value > pages) return
        setEditing(false)
        const next = (value - 1) * folderPageSize
        if (next !== offset) jump(next)
      }} /> / {pages}
  </span>
}

export function FolderPages({ page, name, zh, open, loading, child, list, read, showList }: Props) {
  const pending = zh ? '正在读取…' : 'Loading…'
  if (!page) return child && !open ? (
    <button type="button" className="hub-btn hub-btn--sm hub-page-unread" disabled={loading}
      aria-label={zh ? `读取${name}的统计` : `Read totals for ${name}`}
      onClick={() => read({ groupBy: 'none', summaryOnly: true })}>
      {loading ? pending : zh ? '读取统计' : 'Load counts'}
    </button>
  ) : null
  const { complete, fileCount, folderCount, offset, groupBy, groupKey, snapshotId, types, groups, matchedCount } = page
  const label = (b: Count) => zh || !Object.hasOwn(labels, b.key) ? b.label : labels[b.key]
  const current = { groupBy, snapshotId, groupKey: groupKey ?? undefined }
  const end = Math.min(offset + folderPageSize, matchedCount)
  const total = complete
    ? zh ? `本层 · ${fileCount} 个文件 · ${folderCount} 个目录` : `Direct · ${fileCount} files · ${folderCount} folders`
    : zh ? '本层统计未完成' : 'Direct counts incomplete'
  return (
    <div className={`hub-folder-page${list ? ' hub-folder-page--list' : ''}`} aria-busy={loading}
      onPointerDown={e => e.stopPropagation()} onClick={e => e.stopPropagation()}>
      <div className="hub-page-summary">
        <span className={complete ? '' : 'hub-page-incomplete'}>{total}</span>
        {!complete && fileCount + folderCount > 0 &&
          <span>{zh ? `已读 ${fileCount} 个文件 · ${folderCount} 个目录` : `Read ${fileCount} files · ${folderCount} folders`}</span>}
        {child && !list && <button type="button" className="hub-icon-btn" disabled={loading}
          aria-label={zh ? `刷新${name}` : `Refresh ${name}`} onClick={() => read({ groupBy, summaryOnly: !open })}>
          <RefreshCw size={12} />
        </button>}
        {loading && <span role="status">{pending}</span>}
      </div>
      {types.length > 0 && <div className="hub-page-types">
        {types.map(b => <span key={b.key}>{label(b)} {b.count}</span>)}
      </div>}
      {open && !page.summaryOnly && <>
        <div className="hub-page-filters">
          <select aria-label={zh ? '目录分组' : 'Group folder by'} disabled={loading} value={groupBy}
            onChange={e => read({ groupBy: e.target.value as GroupBy })}>
            {modes.map(([key, cn, en]) => <option key={key} value={key}>{zh ? cn : en}</option>)}
          </select>
          {groupBy !== 'none' && <select aria-label={zh ? '选择分组' : 'Select group'} disabled={loading}
            title={groupKey ? label(groups.find(b => b.key === groupKey)!) : undefined} value={groupKey ?? ''}
            onChange={e => read({ groupBy, snapshotId, groupKey: e.target.value || undefined })}>
            <option value="">{zh ? '全部' : 'All'} ({fileCount + folderCount})</option>
            {groups.map(b => <option key={b.key} value={b.key}>{label(b)} ({b.count})</option>)}
          </select>}
          {!list && end - offset > 28 && <button type="button" className="hub-btn hub-btn--sm"
            disabled={loading} onClick={showList}>{zh ? '本页列表' : 'List page'}</button>}
        </div>
        {(offset > 0 || end < matchedCount) && <div className="hub-page-nav">
          <button type="button" className="hub-icon-btn" aria-label={zh ? '上一页' : 'Previous page'}
            disabled={loading || offset === 0} onClick={() => read({ ...current, offset: Math.max(0, offset - folderPageSize) })}>
            <ChevronLeft size={15} />
          </button>
          <PageRange key={snapshotId + offset} zh={zh} loading={loading} offset={offset} total={matchedCount}
            jump={next => read({ ...current, offset: next })} />
          <button type="button" className="hub-icon-btn" aria-label={zh ? '下一页' : 'Next page'}
            disabled={loading || end === matchedCount} onClick={() => read({ ...current, offset: end })}>
            <ChevronRight size={15} />
          </button>
        </div>}
      </>}
    </div>
  )
}
