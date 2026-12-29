import { useCallback, useLayoutEffect, useMemo, useRef, useState, type RefObject } from 'react'
import { ChevronDown, ChevronUp, Eraser, Search, X } from 'lucide-react'
import type { HubReferenceEntries } from '../bridge/hub'
import { findBranches, searchCanvas, type FindHit, type FindSource } from './canvasFindModel'
import { useFindPaths } from './useFindPaths'
import './canvasFind.css'

type Position = { x: number; y: number }
type Controls = {
  searchSpace?: (value: string) => void
  selection?: FindHit
  session: string
  invalidate: (id: string, code: string) => void
  zh: boolean
  enabled: boolean
  blocked: boolean
  stage: RefObject<HTMLDivElement | null>
  livePan: RefObject<Position>
  liveZoom: RefObject<number>
  move: (pan: Position, zoom: number) => void
}

function FileMatch({ name }: { name: string }) {
  const dot = name.lastIndexOf('.')
  const split = dot > 0 ? dot : name.length
  return <span className="hub-find-label hub-find-file" role="group" title={name} aria-label={name}>
    <span aria-hidden="true">{name.slice(0, split)}</span>
    {split < name.length && <span aria-hidden="true">{name.slice(split)}</span>}
  </span>
}

export function useCanvasFind(source: FindSource, controls: Controls) {
  const { project, meta, state, listings, loading, batches } = source
  const { zh, enabled, blocked, stage, livePan, liveZoom, move } = controls
  const input = useRef<HTMLInputElement>(null)
  const trigger = useRef<HTMLButtonElement>(null)
  const origin = useRef<{ pan: Position; zoom: number } | null>(null)
  const [query, setQuery] = useState<string | null>(null)
  const [index, setIndex] = useState(0)
  const [rows, setRows] = useState(new Map<string, HubReferenceEntries>())
  const publishRows = useCallback((id: string, data?: HubReferenceEntries) => {
    setRows(prev => {
      if (prev.get(id) === data) return prev
      const next = new Map(prev)
      if (data) next.set(id, data)
      else next.delete(id)
      return next
    })
  }, [])
  const open = enabled && query !== null
  const results = useMemo(() => searchCanvas({ project, meta, state, listings, loading, batches }, query ?? '', rows),
    [project, meta, state, listings, loading, batches, query, rows])
  const count = results.length
  const current = count ? index % count : 0
  const hit = open ? results[current] : enabled ? controls.selection : undefined
  const { extra, pending } = useFindPaths(controls.session, source, hit, controls.invalidate)
  const branches = useMemo(() => findBranches(hit?.paths), [hit])
  const change = (value: string) => { setQuery(value); setIndex(0) }
  const step = (delta: number) => {
    if (!count) return
    setIndex(i => (i + delta + count) % count)
    input.current?.focus()
  }
  const start = () => {
    if (!enabled || blocked) return
    if (!origin.current) {
      origin.current = { pan: { ...livePan.current }, zoom: liveZoom.current }
      change('')
    } else input.current?.select()
  }
  const close = () => {
    const previous = origin.current
    if (!previous) return
    origin.current = null
    setQuery(null)
    setIndex(0)
    move(previous.pan, previous.zoom)
    if (enabled) trigger.current?.focus({ preventScroll: true })
  }
  useLayoutEffect(() => {
    if (!enabled) close()
    else if (open) input.current?.focus()
  }, [open, enabled])
  useLayoutEffect(() => {
    if (!enabled) return
    const onKey = (event: KeyboardEvent) => {
      if (event.defaultPrevented || event.isComposing || event.keyCode === 229 || blocked) return
      const target = event.target instanceof HTMLElement ? event.target : null
      if (target !== input.current && target?.closest('input,textarea,select,[contenteditable=true],[role=dialog]')) return
      if ((event.ctrlKey || event.metaKey) && !event.shiftKey && !event.altKey && event.key.toLowerCase() === 'f') {
        event.preventDefault()
        start()
      } else if (open && event.key === 'Escape') {
        event.preventDefault()
        event.stopImmediatePropagation()
        close()
      } else if (open && event.key === 'Enter' && target === input.current && !event.ctrlKey && !event.metaKey && !event.altKey) {
        event.preventDefault()
        step(event.shiftKey ? -1 : 1)
      }
    }
    window.addEventListener('keydown', onKey, true)
    window.addEventListener('folderweave-hub-roots-changed', close, true)
    return () => {
      window.removeEventListener('keydown', onKey, true)
      window.removeEventListener('folderweave-hub-roots-changed', close, true)
    }
  })

  // 只用渲染节点量取坐标。关系线的 SVG 要等两端展开并完成测量后才出现。
  useLayoutEffect(() => {
    const root = stage.current
    if (!root || !hit || pending) return
    let element: Element | undefined
    let frame = 0
    const observer = new MutationObserver(locate)
    function locate() {
      const attr = hit!.relationId ? 'data-relation-id' : 'data-canvas-node-key'
      element = Array.from(root!.querySelectorAll('[' + attr + ']'))
        .find(el => el.getAttribute(attr) === (hit!.relationId ?? hit!.key))
      if (!element) return
      observer.disconnect()
      element.setAttribute('data-find-current', 'true')
      frame = requestAnimationFrame(() => {
        if (!element?.isConnected) return
        // 顶部项目档案带位于缩放视口之外，高亮并确保可见即可，不平移画布坐标。
        const viewport = root!.querySelector('.hub-pcanvas-viewport')
        if (viewport && !viewport.contains(element)) {
          if (typeof (element as HTMLElement).scrollIntoView === 'function') {
            ;(element as HTMLElement).scrollIntoView({ block: 'nearest', inline: 'nearest' })
          }
          return
        }
        const scroll = element.closest<HTMLElement>('.hub-reference-entries')
        if (scroll) {
          // 矩形来自缩放后的屏幕，scrollTop 与 clientHeight 使用未缩放的布局像素。
          const list = scroll.getBoundingClientRect()
          const row = element.getBoundingClientRect()
          const scale = scroll.offsetHeight && list.height ? list.height / scroll.offsetHeight : liveZoom.current
          scroll.scrollTop += (row.top + row.height / 2 - list.top) / scale - scroll.clientTop - scroll.clientHeight / 2
        }
        const box = (element.querySelector(':scope > rect') ?? element).getBoundingClientRect()
        const canvasRect = root!.querySelector('.hub-pcanvas-canvas-area')?.getBoundingClientRect()
        const area = canvasRect && canvasRect.width && canvasRect.height ? canvasRect : root!.getBoundingClientRect()
        const x = livePan.current.x + area.left + area.width / 2 - box.left - box.width / 2
        const y = livePan.current.y + area.top + area.height / 2 - box.top - box.height / 2
        if (area.width && area.height) move({ x: Math.round(x), y: Math.round(y) }, liveZoom.current)
      })
    }
    observer.observe(root, { childList: true, subtree: true })
    locate()
    return () => {
      observer.disconnect()
      cancelAnimationFrame(frame)
      element?.removeAttribute('data-find-current')
    }
  }, [stage, hit, livePan, liveZoom, move, pending])

  const label = zh ? '搜索本画布' : 'Find on this canvas'
  const tool = enabled && <button type="button" ref={trigger} className="hub-btn hub-btn--sm" disabled={blocked}
    aria-label={label} title={label + ' (Ctrl / ⌘ F)'} aria-expanded={open} onClick={start}>
    <Search size={14} />
  </button>
  const bar = open && <div role="search" className="hub-canvas-find" aria-label={label}>
    <input ref={input} className="hub-input" type="search" value={query} placeholder={label}
      aria-label={zh ? '本画布搜索词' : 'Search this canvas'} onChange={e => change(e.target.value)} />
    <span className="hub-find-count" role="status">{count ? (current + 1) + ' / ' + count :
      query.trim() ? (zh ? '已加载内容无匹配项' : 'No matches in loaded content') : ''}</span>
    {query.trim() && controls.searchSpace && <button type="button" className="hub-btn hub-btn--sm"
      onClick={() => { controls.searchSpace?.(query.trim()); close() }}>
      {zh ? '转搜空间文件' : 'Search workspace files'}
    </button>}
    <button type="button" className="hub-icon-btn" disabled={!query} aria-label={zh ? '清空搜索' : 'Clear search'}
      title={zh ? '清空搜索' : 'Clear search'} onClick={() => { change(''); input.current?.focus() }}><Eraser size={15} /></button>
    <button type="button" className="hub-icon-btn" disabled={!count} aria-label={zh ? '上一个' : 'Previous match'}
      title={zh ? '上一个 (Shift + Enter)' : 'Previous (Shift + Enter)'} onClick={() => step(-1)}><ChevronUp size={16} /></button>
    <button type="button" className="hub-icon-btn" disabled={!count} aria-label={zh ? '下一个' : 'Next match'}
      title={zh ? '下一个 (Enter)' : 'Next (Enter)'} onClick={() => step(1)}><ChevronDown size={16} /></button>
    <button type="button" className="hub-icon-btn" aria-label={zh ? '退出搜索' : 'Close search'}
      title={zh ? '退出搜索 (Esc)' : 'Close search (Esc)'} onClick={close}><X size={16} /></button>
    {hit && (hit.fileName && !pending ? <FileMatch name={hit.label} /> :
      <span className="hub-find-label">{pending ? (zh ? '正在定位…' : 'Locating…') : hit.label.slice(0, 180)}</span>)}
  </div>
  return { open, tool, bar, hit, branches, publishRows, extra }
}
