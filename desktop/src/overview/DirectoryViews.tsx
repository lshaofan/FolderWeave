import { useEffect, useLayoutEffect, useMemo, useRef, useState, type CSSProperties, type KeyboardEvent } from 'react'
import { ArrowUp, ChevronDown, ChevronLeft, ChevronRight } from 'lucide-react'
import { readThumbnail } from '../bridge/overview'
import { formatSize } from '../Folder'
import { FileTypeIcon } from '../workbench/FileTypeIcon'
import { ancestorsOf, dateOf, extension, rootId, type Directory, type DirectoryEntry } from './directory'
import type { Copy, Language } from './copy'
import { EntryLabel } from './EntryLabel'

const pageSize = 60
type Selection = {
  selected: string
  select: (id: string) => void
}
type Props = Selection & { graph: Directory; t: Copy; language: Language }

function label(item: DirectoryEntry, t: Copy) {
  return item.state === 'present' ? item.name : `${item.name} · ${t[item.state]}`
}

function EntryName({ item, t, selected, select, onOpenFolder }: Selection & {
  item: DirectoryEntry
  t: Copy
  onOpenFolder?: (id: string) => void
}) {
  const canEnter = item.kind === 'folder' && item.state === 'present' && !!onOpenFolder
  return <button type="button" className="ov-entry-name" aria-label={label(item, t)} aria-pressed={selected === item.id} data-entry-id={item.id}
    title={item.path.join(' / ')}
    onClick={() => select(item.id)}
    onDoubleClick={event => {
      if (canEnter) {
        event.stopPropagation()
        onOpenFolder(item.id)
      }
    }}
    onKeyDown={event => {
      if (canEnter && event.key === 'Enter' && !event.nativeEvent.isComposing) {
        event.preventDefault()
        onOpenFolder(item.id)
      }
    }}>
    <FileTypeIcon kind={item.kind} name={item.name} size={18} />
    <EntryLabel name={item.name} file={item.kind === 'file'}/>
    {item.state !== 'present' && <span className="ov-file-state" data-state={item.state}>{t[item.state]}</span>}
  </button>
}

function FolderBreadcrumbBar({ graph, root, folderId, count, t, onOpenFolder }: {
  graph: Directory
  root: string
  folderId: string
  count: number
  t: Copy
  onOpenFolder: (id: string) => void
}) {
  const trail = useMemo(() => ancestorsOf(graph, folderId), [graph, folderId])
  const parentId = folderId === rootId ? rootId : (graph.byId.get(folderId)?.parent ?? rootId)
  return <div className="ov-folder-bar" role="navigation" aria-label={t.path}>
    <button type="button" className="ov-folder-up" aria-label={t.back} title={t.back}
      disabled={folderId === rootId} onClick={() => onOpenFolder(parentId)}>
      <ArrowUp aria-hidden="true"/>
    </button>
    <div className="ov-folder-crumbs">
      <button type="button" className="ov-folder-crumb" aria-current={folderId === rootId ? 'location' : undefined}
        onClick={() => onOpenFolder(rootId)}>
        <bdi>{root}</bdi>
      </button>
      {trail.map((seg, idx) => <span key={seg.id} className="ov-folder-crumb-seg">
        <ChevronRight aria-hidden="true"/>
        <button type="button" className="ov-folder-crumb"
          aria-current={idx === trail.length - 1 ? 'location' : undefined}
          onClick={() => onOpenFolder(seg.id)}>
          <bdi>{seg.name}</bdi>
        </button>
      </span>)}
    </div>
    <span className="ov-folder-count">{count} {t.entries}</span>
  </div>
}

function PageButtons({ page, total, change, t }: {
  page: number; total: number; change: (page: number) => void; t: Copy
}) {
  if (total <= pageSize) return null
  const pages = Math.ceil(total / pageSize)
  return <div className="ov-pages">
    <button type="button" aria-label={t.previous} disabled={page === 0} onClick={() => change(page - 1)}><ChevronLeft/></button>
    <span>{page + 1} / {pages}</span>
    <button type="button" aria-label={t.next} disabled={page + 1 === pages} onClick={() => change(page + 1)}><ChevronRight/></button>
  </div>
}

function initialPage(index:number) {
  return Math.max(0,Math.floor(index / pageSize))
}

export function DirectoryTree({ graph, t, selected, select, expanded, toggle, reveal, onMove }: Omit<Props, 'language'> & {
  onMove?: (id: string) => void
  expanded: Set<string>; toggle: (id: string) => void; reveal?: {id:string}
}) {
  const nodes = useRef(new Map<string, HTMLButtonElement>())
  const rows = useMemo(() => {
    const result: { item: DirectoryEntry; depth: number }[] = []
    function visit(id: string, depth: number) {
      for (const item of graph.children.get(id) ?? []) {
        result.push({ item, depth })
        if (expanded.has(item.id)) visit(item.id, depth + 1)
      }
    }
    visit(rootId, 0)
    return result
  }, [graph, expanded])
  const [requested, setPage] = useState(()=>initialPage(rows.findIndex(row=>row.item.id===selected)))
  const page = Math.min(requested,initialPage(rows.length-1))
  const items = rows.slice(page*pageSize,(page+1)*pageSize)
  const tabbable = items.some(({ item }) => item.id === selected) ? selected : items[0]?.item.id
  const pendingFocus=useRef<string|undefined>(undefined)
  const consumed=useRef<typeof reveal>(undefined)
  useLayoutEffect(()=>{
    if(reveal&&consumed.current!==reveal){
      const index=rows.findIndex(row=>row.item.id===reveal.id)
      if(index<0)return
      consumed.current=reveal
      pendingFocus.current=reveal.id
      setPage(initialPage(index))
    }
    if(!pendingFocus.current)return
    const button=nodes.current.get(pendingFocus.current)
    if(!button)return
    pendingFocus.current=undefined
    button.focus({preventScroll:true})
    button.scrollIntoView?.({block:'nearest'})
  },[rows,page,reveal,selected])
  function move(event: KeyboardEvent<HTMLButtonElement>, item: DirectoryEntry, index: number) {
    let next: string | undefined
    if (event.key === 'ArrowUp') next = rows[page*pageSize+index-1]?.item.id
    else if (event.key === 'ArrowDown') next = rows[page*pageSize+index+1]?.item.id
    else if (event.key === 'ArrowLeft') {
      if (expanded.has(item.id)) toggle(item.id)
      else next = item.parent
    } else if (event.key === 'ArrowRight') {
      const child = graph.children.get(item.id)?.[0]
      if (!child) return
      if (expanded.has(item.id)) next = child.id
      else toggle(item.id)
    } else if (event.key === 'Home') next = items[0]?.item.id
    else if (event.key === 'End') next = items.at(-1)?.item.id
    else return
    event.preventDefault()
    if (next && next!==rootId) {
      const index=rows.findIndex(row=>row.item.id===next)
      if(index<0)return
      if (onMove) onMove(next)
      else select(next)
      if(nodes.current.has(next))nodes.current.get(next)?.focus()
      else {pendingFocus.current=next;setPage(initialPage(index))}
    }
  }

  return <section className="ov-scroll" aria-label={t.tree}>
    <ul className="ov-tree">
      {items.map(({ item, depth }, index) => {
        const open = expanded.has(item.id)
        const branch = graph.children.get(item.id)?.length
        return <li key={item.id} style={{ '--tree-indent': Math.min(depth, 12) * 20 + 'px' } as CSSProperties}
          data-selected={selected === item.id}>
          {branch ? <button type="button" className="ov-tree-toggle" aria-expanded={open}
            aria-label={(open ? t.collapse : t.expand) + ' ' + item.name} onClick={() => toggle(item.id)}>
            {open ? <ChevronDown/> : <ChevronRight/>}
          </button> : <span className="ov-tree-indent"/>}
          <button type="button" aria-label={label(item, t)} aria-pressed={selected === item.id} data-entry-id={item.id} className="ov-entry-name"
            tabIndex={item.id === tabbable ? 0 : -1} title={item.path.join(' / ')}
            ref={element => { if (element) nodes.current.set(item.id, element); else nodes.current.delete(item.id) }}
            onClick={() => select(item.id)} onDoubleClick={() => { if (branch) toggle(item.id) }}
            onKeyDown={event => move(event, item, index)}>
            <FileTypeIcon kind={item.kind} name={item.name} size={18} /><EntryLabel name={item.name} file={item.kind === 'file'}/>
            {item.state !== 'present' && <span className="ov-file-state" data-state={item.state}>{t[item.state]}</span>}
          </button>
        </li>
      })}
    </ul>
    <PageButtons {...{page,t}} total={rows.length} change={setPage}/>
  </section>
}

type ThumbJob = () => Promise<void>
const thumbnailQueue = new Set<ThumbJob>()
let activeThumbnails = 0
function drainThumbnails() {
  for (const job of thumbnailQueue) {
    if (activeThumbnails === 3) break
    thumbnailQueue.delete(job)
    activeThumbnails++
    void job().finally(() => { activeThumbnails--; drainThumbnails() })
  }
}

function formatThumbTime(date: Date | null): string {
  if (!date || Number.isNaN(date.getTime())) return ''
  const pad = (n: number) => String(n).padStart(2, '0')
  return `${date.getFullYear()}/${date.getMonth() + 1}/${date.getDate()} ${pad(date.getHours())}:${pad(date.getMinutes())}`
}

function Thumbnail({ session, cursor, revision, item }: { session: string; cursor: string; revision: string; item: DirectoryEntry }) {
  const target = useRef<HTMLSpanElement>(null)
  const [url, setUrl] = useState<string | null>(null)
  const ext = extension(item.name)
  const isImage = item.kind === 'file' && (ext === 'JPEG' || ext === 'JPG' || ext === 'PNG')
  const supported = isImage && item.state === 'present' && item.size !== null && item.size <= 512 * 1024
  useEffect(() => {
    if (!supported || !target.current || typeof IntersectionObserver !== 'function') return
    let live = true
    let started = false
    let finished = false
    async function job() {
      // 目录切换已移除节点时，上一批 Promise 可能先于被动 effect 的清理释放名额。
      if (!live || !target.current?.isConnected) return
      started = true
      try {
        const data = await readThumbnail(session, cursor, item.id, revision)
        if (live && data && /^data:image\/(png|jpeg);base64,/.test(data)) setUrl(data)
      } catch {
        // 文件类型图标始终作为本地预览的后备。
      } finally { finished = true }
    }
    const observer = new IntersectionObserver(entries => {
      if (!live || started || finished) return
      if (!entries.at(-1)?.isIntersecting) { thumbnailQueue.delete(job); return }
      thumbnailQueue.add(job)
      drainThumbnails()
    })
    observer.observe(target.current)
    return () => {
      live = false
      observer.disconnect()
      thumbnailQueue.delete(job)
    }
  }, [cursor, item.id, revision, session, supported])

  return <span className="ov-thumbnail" ref={target}>
    {url ? <img src={url} alt="" /> : <FileTypeIcon kind={item.kind} name={item.name} ext={ext} size={56} />}
  </span>
}

export function DirectoryThumbnails({ graph, root, folderId, onOpenFolder, t, selected, select, session, cursor, revision }: Omit<Props, 'language'> & {
  root: string; folderId: string; onOpenFolder: (id: string) => void; session: string; cursor: string; revision: string
}) {
  const folderItems = useMemo(() => graph.children.get(folderId) ?? [], [graph, folderId])
  const [requested, setPage] = useState(() => initialPage(folderItems.findIndex(item => item.id === selected)))
  useEffect(() => {
    setPage(initialPage(folderItems.findIndex(item => item.id === selected)))
  }, [folderId, folderItems, selected])
  const page = Math.max(0, Math.min(requested, Math.ceil(folderItems.length / pageSize) - 1))
  const items = folderItems.slice(page * pageSize, (page + 1) * pageSize)
  const parentId = folderId === rootId ? rootId : (graph.byId.get(folderId)?.parent ?? rootId)
  return <section className="ov-scroll ov-folder-view" aria-label={t.thumbnails}
    onKeyDown={event => {
      if (event.key === 'Backspace' && folderId !== rootId && !(event.target instanceof HTMLInputElement || event.target instanceof HTMLTextAreaElement)) {
        event.preventDefault()
        onOpenFolder(parentId)
      }
    }}>
    <FolderBreadcrumbBar {...{ graph, root, folderId, t, onOpenFolder }} count={folderItems.length}/>
    {items.length === 0 ? <div className="ov-empty" role="status">
      <p>{t.empty}</p>
      {folderId !== rootId && <button type="button" onClick={() => onOpenFolder(parentId)}>{t.back}</button>}
    </div> : <ul className="ov-gallery">
      {items.map(item => {
        const modified = formatThumbTime(dateOf(item))
        const canEnter = item.kind === 'folder' && item.state === 'present'
        return <li key={item.id}>
          <button type="button" aria-label={label(item, t)} aria-pressed={selected === item.id} data-entry-id={item.id}
            title={item.path.join(' / ')}
            onClick={() => select(item.id)}
            onDoubleClick={() => { if (canEnter) onOpenFolder(item.id) }}
            onKeyDown={event => {
              if (canEnter && event.key === 'Enter' && !event.nativeEvent.isComposing) {
                event.preventDefault()
                onOpenFolder(item.id)
              }
            }}>
            <Thumbnail key={revision} {...{ session, cursor, revision, item }}/>
            <EntryLabel name={item.name} file={item.kind === 'file'}/>
            {modified && <time className="ov-tile-time">{modified}</time>}
            {item.state !== 'present' && <span className="ov-file-state" data-state={item.state}>{t[item.state]}</span>}
          </button>
        </li>
      })}
    </ul>}
    <PageButtons {...{ page, t }} total={folderItems.length} change={setPage}/>
  </section>
}

export function DirectoryList({ graph, root, folderId, onOpenFolder, t, language, selected, select }: Props & {
  root: string; folderId: string; onOpenFolder: (id: string) => void
}) {
  const folderItems = useMemo(() => graph.children.get(folderId) ?? [], [graph, folderId])
  const [requested, setPage] = useState(() => initialPage(folderItems.findIndex(item => item.id === selected)))
  useEffect(() => {
    setPage(initialPage(folderItems.findIndex(item => item.id === selected)))
  }, [folderId, folderItems, selected])
  const page = Math.max(0, Math.min(requested, Math.ceil(folderItems.length / pageSize) - 1))
  const items = folderItems.slice(page * pageSize, (page + 1) * pageSize)
  const dateFormat = new Intl.DateTimeFormat(language, { dateStyle: 'short', timeStyle: 'short' })
  const parentId = folderId === rootId ? rootId : (graph.byId.get(folderId)?.parent ?? rootId)
  return <section className="ov-scroll ov-folder-view" aria-label={t.list}
    onKeyDown={event => {
      if (event.key === 'Backspace' && folderId !== rootId && !(event.target instanceof HTMLInputElement || event.target instanceof HTMLTextAreaElement)) {
        event.preventDefault()
        onOpenFolder(parentId)
      }
    }}>
    <FolderBreadcrumbBar {...{ graph, root, folderId, t, onOpenFolder }} count={folderItems.length}/>
    {items.length === 0 ? <div className="ov-empty" role="status">
      <p>{t.empty}</p>
      {folderId !== rootId && <button type="button" onClick={() => onOpenFolder(parentId)}>{t.back}</button>}
    </div> : <table className="ov-table">
      <thead><tr>{[t.columnName, t.path, t.type, t.size, t.modified].map(title => <th scope="col" key={title}>{title}</th>)}</tr></thead>
      <tbody>{items.map(item => {
        const modified = dateOf(item)
        const parent = item.path.slice(0, -1).join(' / ')
        const canEnter = item.kind === 'folder' && item.state === 'present'
        const childCount = item.kind === 'folder' ? (graph.children.get(item.id)?.length ?? 0) : 0
        return <tr key={item.id} data-selected={selected === item.id}
          onDoubleClick={() => { if (canEnter) onOpenFolder(item.id) }}>
          <td>
            <div className="ov-list-name-cell">
              <EntryName {...{ item, t, selected, select, onOpenFolder }}/>
              {canEnter && <button type="button" className="ov-list-enter"
                aria-label={`${t.focus} ${item.name}`} title={t.focus}
                onClick={event => { event.stopPropagation(); onOpenFolder(item.id) }}>
                <ChevronRight aria-hidden="true"/>
              </button>}
            </div>
          </td>
          <td title={parent}><bdi>{parent || root}</bdi></td>
          <td>{item.kind === 'folder' ? (childCount > 0 ? `${t.folder} (${childCount})` : t.folder) : extension(item.name) || t.file}</td>
          <td>{formatSize(item.size)}</td>
          <td>{modified ? dateFormat.format(modified) : '—'}</td>
        </tr>
      })}</tbody>
    </table>}
    <PageButtons {...{ page, t }} total={folderItems.length} change={setPage}/>
  </section>
}

export function DirectoryTimeline({ graph, t, language, selected, select }: Props) {
  const dated = useMemo(() => graph.ordered.flatMap(item => {
    const date = dateOf(item)
    return date && item.state === 'present' ? [{ item, date }] : []
  }).sort((a, b) => b.date.getTime() - a.date.getTime()), [graph])
  const [requested, setPage] = useState(()=>initialPage(dated.findIndex(({item})=>item.id===selected)))
  if (!dated.length) return <p className="ov-empty" role="status">{t.noDates}</p>
  const page = Math.max(0, Math.min(requested, Math.ceil(dated.length / pageSize) - 1))
  const day = new Intl.DateTimeFormat(language, { dateStyle: 'long' })
  const time = new Intl.DateTimeFormat(language, { timeStyle: 'short' })
  const days = new Map<string, typeof dated>()
  for (const entry of dated.slice(page * pageSize, (page + 1) * pageSize)) {
    const label = day.format(entry.date)
    const entries = days.get(label)
    if (entries) entries.push(entry)
    else days.set(label, [entry])
  }
  return <section className="ov-scroll" aria-label={t.timeline}>
    <div className="ov-timeline">
      {[...days].map(([label, entries]) => <section key={label}>
        <h3>{label}</h3>
        <ul>{entries.map(({ item, date }) => <li key={item.id} data-selected={selected === item.id}>
          <time dateTime={date.toISOString()}>{time.format(date)}</time>
          <EntryName {...{ item, t, selected, select }}/>
          <small>{t.modified}</small>
        </li>)}</ul>
      </section>)}
    </div>
    <PageButtons {...{ page, t }} total={dated.length} change={setPage}/>
  </section>
}
