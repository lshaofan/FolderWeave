import { useLayoutEffect, useRef, useState, type MouseEvent, type RefObject } from 'react'
import { ArrowLeft, ChevronRight, Columns2, Keyboard, Lock, Map as MapIcon, Unlock, X } from 'lucide-react'
import { readPreferences, savePreferences, shortcutLabel, type Preferences } from '../canvas/preferences'
import type { Point } from '../canvas/layout'
import './canvasNavigation.css'

type Folder = { folderId: string; relPath: string[]; name: string }
type Snapshot<T> = { value: T; pan: Point; zoom: number; scroll: Point; selected?: string }
type Entry<T> = Folder & { back: Snapshot<T> }
type Geometry = {
  stage: RefObject<HTMLDivElement | null>; viewport: RefObject<HTMLDivElement | null>
  pan: RefObject<Point>; zoom: RefObject<number>; move: (pan: Point, zoom: number) => void
}
type Controls<T> = Geometry & {
  spaceId: string; projectId: string; title: string; zh: boolean; readOnly: boolean
  enabled: boolean; blocked: boolean; finding: boolean; preview: boolean
  allowed: (id: string) => boolean; snapshot: T; restore: (value: T) => void
  choose: (button: HTMLButtonElement) => void; enter: (folder: Folder) => void; notify: (message: string) => void
}
const navButton = 'button[data-nav-path]:not(:disabled)'
const pathOf = (el: HTMLButtonElement) => JSON.parse(el.dataset.navPath!) as string[]
function directory(el: HTMLButtonElement): Folder {
  const [folderId, ...relPath] = pathOf(el)
  return { folderId: folderId!, relPath, name: el.dataset.navFolder! }
}
const pathKey = (folder: Folder) => JSON.stringify([folder.folderId, ...folder.relPath])
const keyOf = (el: Element) => el.closest<HTMLElement>('[data-canvas-node-key]')?.dataset.canvasNodeKey

// 世界坐标由旧视口及缩放中心反算。图形和私有卡片可能为负坐标，不能用 scrollWidth 代替边界。
function frameView(c: Geometry, anchor?: HTMLElement, fit = false) {
  const stage = c.stage.current
  const viewport = c.viewport.current
  if (!stage || !viewport) return
  const area = stage.getBoundingClientRect()
  const view = viewport.getBoundingClientRect()
  if (!area.width || !area.height || !view.width) return
  const outline = stage.querySelector('.hub-pcanvas-outline:not(.hub-pcanvas-outline--collapsed)')?.getBoundingClientRect()
  const ledger = stage.querySelector('.hub-pcanvas-ledger')?.getBoundingClientRect()
  const left = Math.max(area.left, outline?.right ?? area.left) + 16
  const right = area.right - 16
  const top = Math.max(area.top, ledger?.height ? ledger.bottom : area.top) + 16
  const bottom = Math.min(area.bottom - 66, ...Array.from(stage.querySelectorAll(
    '.hub-pcanvas-links-bar, .hub-pcanvas-minimap')).flatMap(el => {
      const bounds = el.getBoundingClientRect()
      return bounds.height ? [bounds.top - 10] : []
    }))
  const nodes = anchor ? [anchor] : Array.from(viewport.querySelectorAll<HTMLElement>(
    '.hub-pcanvas-graph, .hub-free-card, .hub-pcanvas-tree-row, .hub-pcanvas-folder-root, .hub-pcanvas-card, .hub-folder-page'))
  let x = Infinity, y = Infinity, endX = -Infinity, endY = -Infinity
  for (const node of nodes) {
    const rect = node.getBoundingClientRect()
    if (!rect.width || !rect.height) continue
    x = Math.min(x, rect.left); y = Math.min(y, rect.top)
    endX = Math.max(endX, rect.right); endY = Math.max(endY, rect.bottom)
  }
  if (!Number.isFinite(x) || right <= left || bottom <= top) return
  if (!fit && anchor && x >= left && y >= top && endX <= right && endY <= bottom) return
  const scale = view.width / (viewport.offsetWidth || area.width)
  const next = fit ? Math.min(1, (right - left) * scale / (endX - x), (bottom - top) * scale / (endY - y)) : scale
  const cx = view.left + view.width / 2
  const cy = view.top + view.height / 2
  // 局部聚焦从当前分支左侧开始，给右边第一层子节点保留阅读空间。
  const centerX = fit && anchor ? Math.min((left + right) / 2, left + 24 + (endX - x) * next / (2 * scale)) : (left + right) / 2
  c.move({
    x: Math.round(c.pan.current.x + centerX - cx - ((x + endX) / 2 - cx) * next / scale),
    y: Math.round(c.pan.current.y + (top + bottom) / 2 - cy - ((y + endY) / 2 - cy) * next / scale),
  }, next)
}

// 卡片位置使用画布坐标，视口偏移使用屏幕像素。仅把被遮挡的卡片移出浮层。
export function revealDrop(stage: HTMLElement, area: DOMRect, card: DOMRect) {
  if (!area.width || !area.height || !card.width || !card.height) return { x: 0, y: 0 }
  const overlays = Array.from(stage.querySelectorAll(
    '.hub-pcanvas-ledger, .hub-pcanvas-outline, .hub-pcanvas-zoombar, .hub-pcanvas-links-bar, .hub-pcanvas-minimap, .hub-pcanvas-hint',
  )).map(el => el.getBoundingClientRect()).filter(rect => rect.width && rect.height)
  const xs = [0, Math.ceil(area.left + 8 - card.left), Math.floor(area.right - 8 - card.right)]
  const ys = [0, Math.ceil(area.top + 8 - card.top), Math.floor(area.bottom - 8 - card.bottom)]
  for (const r of overlays) {
    xs.push(Math.ceil(r.right + 8 - card.left), Math.floor(r.left - 8 - card.right))
    ys.push(Math.ceil(r.bottom + 8 - card.top), Math.floor(r.top - 8 - card.bottom))
  }
  let nearest = Infinity
  let delta = { x: xs[1]!, y: ys[1]! }
  for (const x of xs) for (const y of ys) {
    if (card.left + x < area.left || card.right + x > area.right ||
        card.top + y < area.top || card.bottom + y > area.bottom) continue
    if (overlays.some(r => card.left + x < r.right && card.right + x > r.left &&
        card.top + y < r.bottom && card.bottom + y > r.top)) continue
    const distance = x * x + y * y
    if (distance < nearest) { nearest = distance; delta = { x, y } }
  }
  return delta
}

export function useCanvasNavigation<T>(c: Controls<T>) {
  const { zh, stage, enabled, blocked, finding } = c
  const storageKey = 'hub:' + JSON.stringify([c.spaceId, c.projectId])
  const [prefs, setPrefs] = useState(() => readPreferences(storageKey, 'tree'))
  const [trail, setTrail] = useState<Entry<T>[]>([])
  const [help, setHelp] = useState(false)
  const helpTrigger = useRef<HTMLButtonElement>(null)
  const arrival = useRef<{ key?: string; reset?: Snapshot<T>; fit?: boolean } | null>(null)
  const pointer = useRef<Snapshot<T> | null>(null)
  const first = useRef<{ folder?: Folder; back: Snapshot<T>; x: number; y: number; time: number } | null>(null)
  const current = enabled && !finding ? trail.at(-1) : undefined
  const both = prefs.mode === 'mindMap'
  const buttons = () => Array.from(stage.current?.querySelectorAll<HTMLButtonElement>(navButton) ?? [])
  const scrollTarget = (area: HTMLElement | null) => {
    const inner = area?.querySelector<HTMLElement>('.hub-pcanvas-canvas-area')
    return inner && (inner.scrollLeft || inner.scrollTop || (!area?.scrollLeft && !area?.scrollTop)) ? inner : area
  }
  const capture = (): Snapshot<T> => {
    const scroller = scrollTarget(stage.current)
    return {
      value: c.snapshot, pan: { ...c.pan.current }, zoom: c.zoom.current,
      scroll: { x: scroller?.scrollLeft ?? 0, y: scroller?.scrollTop ?? 0 },
      selected: document.activeElement && stage.current?.contains(document.activeElement) ? keyOf(document.activeElement) : undefined,
    }
  }
  const enter = (folder: Folder, back = capture()) => {
    if (!enabled || blocked || finding || !c.allowed(folder.folderId)) return
    if (current && pathKey(current) === pathKey(folder)) return
    setTrail([...trail, { ...folder, back }])
    c.enter(folder)
    arrival.current = { key: pathKey(folder) }
  }
  const back = (index = trail.length - 1) => {
    const saved = trail[index]
    if (!saved) return
    setTrail(trail.slice(0, index))
    c.restore(saved.back.value)
    c.move(saved.back.pan, saved.back.zoom)
    arrival.current = { key: pathKey(saved), reset: saved.back }
  }
  const clear = () => {
    first.current = null
    pointer.current = null
    arrival.current = null
    setTrail(old => old.length ? [] : old)
    setHelp(false)
  }
  useLayoutEffect(() => {
    clear()
    setPrefs(readPreferences(storageKey, 'tree'))
    window.addEventListener('folderweave-hub-roots-changed', clear)
    return () => window.removeEventListener('folderweave-hub-roots-changed', clear)
  }, [storageKey])
  useLayoutEffect(() => { if (!enabled) clear() }, [enabled])
  useLayoutEffect(() => { if (finding) setHelp(false) }, [finding])
  useLayoutEffect(() => {
    const next = arrival.current
    const area = stage.current
    if (!next || !area) return
    arrival.current = null
    if (next.fit) { frameView(c, undefined, true); return }
    const all = buttons()
    const el = all.find(b => next.reset?.selected && keyOf(b) === next.reset.selected) ??
      all.find(b => b.dataset.navPath === next.key)
    if (next.reset) {
      const scroller = scrollTarget(area)
      if (scroller) {
        scroller.scrollLeft = next.reset.scroll.x
        scroller.scrollTop = next.reset.scroll.y
      }
      if (scroller !== area) {
        area.scrollLeft = next.reset.scroll.x
        area.scrollTop = next.reset.scroll.y
      }
    }
    const target = el ?? area
    target.focus({ preventScroll: true })
    if (!next.reset && el) frameView(c, el.closest<HTMLElement>('.hub-page-child, .hub-pcanvas-folder-root') ?? el, true)
  })
  const update = (patch: Partial<Preferences>) => {
    const next = { ...prefs, ...patch }
    setPrefs(next)
    if (!c.readOnly && !savePreferences(storageKey, next)) c.notify(zh ? '布局偏好未保存' : 'Layout preference was not saved')
  }
  const toggleLayout = () => {
    const positions = { ...prefs.positions, [prefs.mode]: new Map([[':root', c.pan.current], ['view-scale', { x: c.zoom.current * 1000, y: 0 }]]) }
    const mode = both ? 'tree' : 'mindMap'
    const pan = positions[mode]?.get(':root')
    const zoom = (positions[mode]?.get('view-scale')?.x ?? 0) / 1000
    if (pan && zoom > 0 && zoom <= 1.6) c.move(pan, zoom)
    else arrival.current = { fit: true }
    update({ mode, positions })
  }
  const focus = (button: HTMLButtonElement) => {
    button.focus({ preventScroll: true })
    c.choose(button)
    frameView(c, button)
  }
  const navigate = (button: HTMLButtonElement, key: string) => {
    const all = buttons()
    const path = pathOf(button)
    const parent = JSON.stringify(path.slice(0, -1))
    const outward = button.closest('[data-branch-side="left"]') ? 'ArrowLeft' : 'ArrowRight'
    let target: HTMLButtonElement | undefined
    if (key === 'ArrowUp' || key === 'ArrowDown') {
      const siblings = all.filter(el => JSON.stringify(pathOf(el).slice(0, -1)) === parent)
      target = siblings[siblings.indexOf(button) + (key === 'ArrowUp' ? -1 : 1)]
    } else if (key === outward) {
      target = all.find(el => JSON.stringify(pathOf(el).slice(0, -1)) === button.dataset.navPath)
      if (!target && button.getAttribute('aria-expanded') === 'false') button.click()
    } else target = all.find(el => el.dataset.navPath === parent)
    if (target) focus(target)
  }
  useLayoutEffect(() => {
    if (!enabled || blocked || finding) return
    const keydown = (e: KeyboardEvent) => {
      if (e.defaultPrevented || e.isComposing || e.keyCode === 229 || e.metaKey || e.ctrlKey || e.altKey) return
      const target = e.target instanceof Element ? e.target : undefined
      if (target?.closest('input,textarea,select,[contenteditable=true],[role=dialog],[role=menu]')) return
      if (target && target !== document.body && !stage.current?.contains(target) && !target.closest('.hub-focus-path') &&
          !(e.key === 'Escape' && target.closest('.hub-pcanvas-page'))) return
      const node = target?.closest<HTMLButtonElement>(navButton)
      const shortcut = e.shiftKey ? 'Shift+' + (e.code?.replace(/^Digit/, '') || e.key) : ''
      if (e.key === 'Escape' && help) { setHelp(false); helpTrigger.current?.focus() }
      else if (e.key === 'Escape' && current && !c.preview) back()
      else if (shortcut === prefs.shortcuts.fit) frameView(c, undefined, true)
      else if (node && (shortcut === prefs.shortcuts.focus || e.key === 'Enter') && node.dataset.navFolder) enter(directory(node))
      else if (node && !e.shiftKey && /^Arrow(Up|Down|Left|Right)$/.test(e.key)) navigate(node, e.key)
      else return
      e.preventDefault()
      e.stopPropagation()
    }
    window.addEventListener('keydown', keydown, true)
    return () => window.removeEventListener('keydown', keydown, true)
  })

  const pointerDown = () => { pointer.current = capture() }
  const click = (e: MouseEvent) => {
    if (e.detail === 1) {
      const el = e.target as Element
      const button = el.closest<HTMLButtonElement>(navButton)
      first.current = button || el.closest('button, input, textarea, .hub-pcanvas-card, .hub-free-card, .hub-pcanvas-center')
        ? { folder: button?.dataset.navFolder ? directory(button) : undefined, back: pointer.current ?? capture(),
          x: e.clientX, y: e.clientY, time: e.timeStamp } : null
      pointer.current = null
    } else if (e.detail === 2 && first.current?.folder) {
      // 首击展开会移动整个分支，第二击可能命中空白、文件或其他操作。
      e.stopPropagation()
      e.preventDefault()
    }
  }
  const double = (e: MouseEvent) => {
    const saved = first.current
    first.current = null
    const direct = (e.target as Element).closest<HTMLButtonElement>(navButton)
    const pair = saved && e.detail === 2 && e.timeStamp - saved.time < 1500 &&
      Math.abs(e.clientX - saved.x) <= 8 && Math.abs(e.clientY - saved.y) <= 8 ? saved : null
    const folder = pair ? pair.folder : direct?.dataset.navFolder ? directory(direct) : undefined
    if (!folder && (!pair || direct || (e.target as Element).closest('[data-reference-open]'))) return
    e.preventDefault()
    e.stopPropagation()
    if (folder && !e.ctrlKey && !e.metaKey && !e.shiftKey && !e.altKey) enter(folder, pair?.back)
  }
  const crumbs = current && <nav aria-label={zh ? '聚焦路径' : 'Focus path'} className="hub-focus-path">
    <button type="button" className="hub-icon-btn" title={zh ? '返回上一级 (Esc)' : 'Back one level (Esc)'} onClick={() => back()}><ArrowLeft size={14} /></button>
    <button type="button" title={c.title} onClick={() => back(0)}>{c.title}</button>
    {trail.map((entry, index) => <span key={pathKey(entry)}>
      <ChevronRight size={13} />
      {index === trail.length - 1 ? <bdi aria-current="location" title={entry.name}>{entry.name}</bdi> :
        <button type="button" title={entry.name} onClick={() => back(index + 1)}>{entry.name}</button>}
    </span>)}
  </nav>
  const layoutTitle = both ? (zh ? '切换单侧展开' : 'Use one-sided layout') : (zh ? '切换双侧展开' : 'Use two-sided layout')
  const helpTitle = zh ? '查看键位' : 'Keyboard shortcuts'
  const tools = <>
    <button className="hub-icon-btn" type="button" title={layoutTitle} aria-label={layoutTitle} aria-pressed={both}
      disabled={!!current || finding} onClick={toggleLayout}><Columns2 size={14} /></button>
    <button ref={helpTrigger} className="hub-icon-btn" type="button" title={helpTitle} aria-label={helpTitle}
      aria-expanded={help} disabled={finding} onClick={() => setHelp(value => !value)}><Keyboard size={15} /></button>
  </>
  const legend = help && <section className="hub-canvas-keys" aria-label={helpTitle}>
    <header><strong>{helpTitle}</strong><button className="hub-icon-btn" type="button" aria-label={zh ? '关闭键位' : 'Close shortcuts'}
      onClick={() => { setHelp(false); helpTrigger.current?.focus() }}><X size={14} /></button></header>
    {[
      ['↑ ↓', zh ? '同级移动' : 'Previous / next sibling'], ['← →', zh ? '上级与下级' : 'Parent / child'],
      [prefs.shortcuts.focus, zh ? '聚焦目录' : 'Focus folder'], ['Esc', zh ? '返回上一级' : 'Back one level'],
      [prefs.shortcuts.fit, zh ? '适应全图' : 'Fit all'], ['Mod+F', zh ? '搜索本画布' : 'Find on canvas'],
      ['Mod+Z', zh ? '撤销（画布优先）' : 'Undo (canvas first)'],
      ['Mod+Shift+Z', zh ? '重做（画布优先）' : 'Redo (canvas first)'],
      ['E', zh ? '编辑备注' : 'Edit note'], ['T', zh ? '添加待办' : 'Add task'], ['R', zh ? '添加引用' : 'Add reference'],
    ].map(([key, label]) => <div key={key}><kbd>{shortcutLabel(key!)}</kbd><span>{label}</span></div>)}
    <button type="button" className="hub-btn hub-btn--sm" aria-pressed={prefs.minimap} onClick={() => update({ minimap: !prefs.minimap })}>
      <MapIcon size={13} />{zh ? '小地图' : 'Minimap'}</button>
  </section>
  const lockButton = (id: string, position: Point) => {
    const locked = prefs.locked.has(id)
    const label = locked ? (zh ? '解锁位置' : 'Unlock position') : (zh ? '锁定位置' : 'Lock position')
    return <button type="button" className="hub-icon-btn hub-card-position" title={label} aria-label={label} aria-pressed={locked}
      onClick={() => {
        const locks = new Map(prefs.locked)
        if (locked) locks.delete(id)
        else locks.set(id, { x: position.x, y: position.y })
        update({ locked: locks })
      }}>{locked ? <Lock size={13} /> : <Unlock size={13} />}</button>
  }
  return { current, enter, clear, both, prefs, crumbs, tools, legend, lockButton,
    fit: () => frameView(c, undefined, true), pointerDown, click, double }
}
