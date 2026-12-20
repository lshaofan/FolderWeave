import {
  useDeferredValue, useEffect, useLayoutEffect, useMemo, useRef, useState,
  type ButtonHTMLAttributes, type KeyboardEvent, type MouseEvent, type PointerEvent, type ReactNode, type Ref,
} from 'react'
import { ChevronDown, ChevronLeft, ChevronRight, Layers, Search, X } from 'lucide-react'
import { canvasCopy } from './copy'
import { boxBounds, intersects, layoutCanvas, type Box, type CanvasItem, type LayoutMode, type Point } from './layout'
import { Minimap } from './Minimap'
import { readPreferences, savePreferences, type Language, type Preferences } from './preferences'
import { emptyDisclosure, projectCanvas, revealCanvasItem, type CanvasSource, type GroupMode } from './projection'
import { spatialIndex } from './spatial'
import { CanvasTools } from './Tools'
import '../styles/canvas.css'

type Camera = Point & { scale: number }
type Gesture = {
  pointerId: number; origin: Point; camera: Camera; kind: 'pan' | 'box' | 'move'; ids: string[]; moved: boolean
  area?: Box
  delta?: Point
}
type Geometry = Pick<Preferences, 'locked' | 'positions'>
export type CanvasAction = 'child' | 'sibling' | 'rename' | 'preview' | 'exit'
type NodeButton = ButtonHTMLAttributes<HTMLButtonElement> & { 'data-node-id': string; ref: Ref<HTMLButtonElement> }

type Props = {
  source: CanvasSource
  label: string
  storageKey?: string
  reveal?: { id: string; relatedId?: string }
  language: Language
  defaultMode: LayoutMode
  root?: string
  groupings?: ReadonlySet<GroupMode>
  selected?: string
  select: (id: string) => void
  blocked?: boolean
  expanded?: (id: string) => boolean
  toggle?: (id: string) => void
  onFocus?: (id: string) => boolean
  onExit?: () => boolean
  onMove?: (id: string) => void
  onPreview?: (id: string) => void
  onDismissPreview?: () => boolean
  onAction?: (action: CanvasAction, id?: string) => void
  activeRef?: (element: HTMLButtonElement | null, id: string) => void
  renderItem: (item: CanvasItem, position: Box, button: NodeButton, expanded: boolean, toggle: () => void) => ReactNode
  renderEdges?: (positions: ReadonlyMap<string, Box>, items: readonly CanvasItem[], visible: ReadonlySet<string>, selected: ReadonlySet<string>) => ReactNode
}
const noPoints = new Map<string, Point>()
const defaultGroups = new Set<GroupMode>(['none', 'type'])
const noSelection = new Set<string>()
const defaultExpanded = () => true
const minScale = .08
const clamp = (scale: number) => Math.max(minScale, Math.min(2, scale))
const localizedDate = (date: number, language: Language) => new Intl.DateTimeFormat(language, {
  year: 'numeric', month: 'short', day: 'numeric',
}).format(date)

export function CanvasSurface(props: Props) {
  return <OpenSurface key={props.storageKey ?? ''} {...props}/>
}

function OpenSurface({
  label, source, selected, select, blocked = false, storageKey, reveal, language, defaultMode, root,
  groupings = defaultGroups, expanded = defaultExpanded, toggle, onFocus, onExit, onDismissPreview, onAction, onMove, onPreview,
  activeRef, renderItem, renderEdges,
}: Props) {
  const t = canvasCopy[language]
  const viewport = useRef<HTMLDivElement>(null)
  const searchInput = useRef<HTMLInputElement>(null)
  const searchReturn = useRef<HTMLElement | null>(null)
  const searchComposing = useRef(false)
  const nodeRefs = useRef(new Map<string, HTMLButtonElement>())
  const gesture = useRef<Gesture | null>(null)
  const suppressClick = useRef(false)
  const pendingTarget = useRef<{ id: string; center?: boolean; relatedId?: string } | null>(null)
  const [size, setSize] = useState({ w: 900, h: 600, measured: false })
  const [prefs, setPrefs] = useState(() => readPreferences(storageKey, defaultMode))
  const lastSave = useRef(prefs)
  const [saveFailed, setSaveFailed] = useState(false)
  const [disclosure, setDisclosure] = useState(emptyDisclosure)
  const [camera, setCamera] = useState<Camera>({ x: 28, y: 56, scale: 1 })
  const cameraRef = useRef(camera)
  const [drag, setDrag] = useState<{ area?: Box; ids?: readonly string[]; delta?: Point }>()
  const [dragging, setDragging] = useState(false)
  const [groupedSelection, setGroupedSelection] = useState<ReadonlySet<string>>()
  const [localRoot, setLocalRoot] = useState<string>()
  const [searchOpen, setSearchOpen] = useState(false)
  const [query, setQuery] = useState('')
  const [editMode, setEditMode] = useState(false)
  const [history, setHistory] = useState<{ undo: Geometry[]; redo: Geometry[] }>({ undo: [], redo: [] })

  const grouping = groupings.has(prefs.grouping) ? prefs.grouping : 'none'
  const currentRoot = localRoot && source.get(localRoot) ? localRoot : root
  const deferredQuery = useDeferredValue(query)
  const matches = useMemo(() => searchOpen && deferredQuery.trim()
    ? source.search?.(deferredQuery, currentRoot) ?? [] : [], [source, currentRoot, searchOpen, deferredQuery])
  const chosen = groupedSelection ?? (selected ? new Set([selected]) : noSelection)

  const relationOrigin = reveal?.relatedId ? reveal.id : undefined
  const relationTarget = reveal?.relatedId
  const projection = useMemo(() => projectCanvas(source, currentRoot, grouping, disclosure, expanded,
    relationOrigin && relationTarget ? [relationOrigin, relationTarget] : undefined),
    [source, currentRoot, grouping, disclosure, expanded, relationOrigin, relationTarget])
  const byId = useMemo(() => new Map(projection.items.map(item => [item.id, item])), [projection])
  const manual = prefs.positions[prefs.mode] ?? noPoints
  const restPositions = useMemo(() => layoutCanvas(projection.items, prefs.mode, prefs.locked, manual),
    [projection, prefs.mode, prefs.locked, manual])
  const positions = useMemo(() => {
    const delta = drag?.delta
    if (!delta || !drag?.ids?.length) return restPositions
    const next = new Map(restPositions)
    for (const id of drag.ids) {
      const point = next.get(id)
      if (point) next.set(id, { ...point, x: point.x + delta.x, y: point.y + delta.y })
    }
    return next
  }, [restPositions, drag?.delta, drag?.ids])
  const bounds = useMemo(() => boxBounds(restPositions.values()), [restPositions])
  const index = useMemo(() => spatialIndex(positions), [positions])
  const area = { x: -camera.x / camera.scale, y: -camera.y / camera.scale, w: size.w / camera.scale, h: size.h / camera.scale }
  const padding = 120 / camera.scale
  const visible = new Set(index({ x: area.x - padding, y: area.y - padding, w: area.w + 2 * padding, h: area.h + 2 * padding }))
  if (selected && byId.has(selected)) visible.add(selected)
  if (relationOrigin && byId.has(relationOrigin)) visible.add(relationOrigin)
  if (relationTarget && byId.has(relationTarget)) visible.add(relationTarget)

  function setView(next: Camera) {
    const previous = cameraRef.current
    if (![next.x, next.y, next.scale].every(Number.isFinite) ||
        next.x === previous.x && next.y === previous.y && next.scale === previous.scale) return
    cameraRef.current = next
    setCamera(next)
  }

  function center(point: Point, scale = cameraRef.current.scale) {
    setView({ x: size.w / 2 - point.x * scale, y: size.h / 2 - point.y * scale, scale })
  }

  function zoom(value: number, anchor = { x: size.w / 2, y: size.h / 2 }) {
    const current = cameraRef.current
    const scale = clamp(value)
    const ratio = scale / current.scale
    if (ratio === 1) return
    setView({ x: anchor.x - (anchor.x - current.x) * ratio, y: anchor.y - (anchor.y - current.y) * ratio, scale })
  }

  function fit(box = bounds, min = minScale) {
    const scale = Math.max(min, Math.min(1, (size.w - 52) / box.w, (size.h - 128) / box.h))
    center({ x: box.x + box.w / 2, y: box.y + box.h / 2 }, scale)
  }

  function settleView() {
    if (!positions.size) return
    const rootBox = currentRoot !== undefined ? positions.get(currentRoot) : undefined
    if (bounds.w <= size.w - 52 && bounds.h <= size.h - 128) fit()
    else if (rootBox) setView({ x: 30 - rootBox.x, y: size.h * .46 - rootBox.y, scale: 1 })
    else setView({ x: 30 - bounds.x, y: 72 - bounds.y, scale: 1 })
  }

  useLayoutEffect(() => {
    const element = viewport.current
    if (!element) return
    const sync = () => {
      const { width, height } = element.getBoundingClientRect()
      if (width > 0 && height > 0) setSize(value => value.measured && value.w === width && value.h === height ? value : { w: width, h: height, measured: true })
    }
    sync()
    if (typeof ResizeObserver === 'undefined') return
    const observer = new ResizeObserver(sync)
    observer.observe(element)
    return () => observer.disconnect()
  }, [])

  const hasItems = !!projection.items.length
  const previousView = useRef({ root: currentRoot, mode: prefs.mode, grouping, size, hasItems })
  useLayoutEffect(() => {
    const previous = previousView.current
    previousView.current = { root: currentRoot, mode: prefs.mode, grouping, size, hasItems }
    const layoutChanged = prefs.mode !== previous.mode || grouping !== previous.grouping
    if (currentRoot === previous.root && !layoutChanged && hasItems === previous.hasItems &&
        previous.size.measured && (size.w !== previous.size.w || size.h !== previous.size.h)) {
      const current = cameraRef.current
      setView({ ...current, x: current.x + (size.w - previous.size.w) / 2, y: current.y + (size.h - previous.size.h) / 2 })
      return
    }
    if (currentRoot === previous.root && selected && selected !== currentRoot && layoutChanged) {
      const box = restPositions.get(selected)
      if (box) {
        center({ x: box.x + box.w / 2, y: box.y + box.h / 2 })
        return
      }
    }
    settleView()
  }, [currentRoot, prefs.mode, grouping, size, hasItems])

  useLayoutEffect(() => {
    const target = pendingTarget.current
    if (!target) return
    const { id } = target
    const box = restPositions.get(id)
    if (!box) return
    const scale = Math.max(.75, cameraRef.current.scale)
    const related = target.relatedId && restPositions.get(target.relatedId)
    if (target.center && related) {
      fit(boxBounds([box, related]))
      target.center = false
    } else if (!related && (target.center || scale !== cameraRef.current.scale || !intersects(box, area))) {
      center({ x: box.x + box.w / 2, y: box.y + box.h / 2 }, scale)
      target.center = false
    }
    const element = nodeRefs.current.get(id)
    if (element && !element.disabled) {
      element.focus({ preventScroll: true })
      pendingTarget.current = null
    }
  })

  function save() {
    const saved = savePreferences(storageKey, prefs)
    if (saved) lastSave.current = prefs
    setSaveFailed(!saved)
  }
  useEffect(() => {
    if (lastSave.current !== prefs) save()
  }, [storageKey, prefs])
  useEffect(() => {
    const element = viewport.current
    if (!element) return
    function wheel(event: WheelEvent) {
      if (event.shiftKey && !event.ctrlKey && !event.metaKey || Math.abs(event.deltaX) > Math.abs(event.deltaY)) {
        const current = cameraRef.current
        setView({ ...current, x: current.x - (event.deltaX || event.deltaY), y: current.y - (event.deltaX ? event.deltaY : 0) })
      } else {
        const rect = element!.getBoundingClientRect()
        const dy = event.deltaY * (event.deltaMode === 1 ? 16 : event.deltaMode === 2 ? size.h : 1)
        zoom(cameraRef.current.scale * Math.exp(-dy * .004), { x: event.clientX - rect.left, y: event.clientY - rect.top })
      }
      event.preventDefault()
    }
    element.addEventListener('wheel', wheel, { passive: false })
    return () => element.removeEventListener('wheel', wheel)
  }, [size.h, size.w])

  function change(next: Partial<Preferences>) {
    setPrefs(previous => ({ ...previous, ...next }))
  }

  function commit(next: Geometry) {
    setHistory(value => {
      const previous = { locked: prefs.locked, positions: prefs.positions }
      return { undo: [...value.undo.slice(-39), previous], redo: [] }
    })
    change(next)
  }

  function undoRedo(redo: boolean) {
    const previous = { locked: prefs.locked, positions: prefs.positions }
    const next = (redo ? history.redo : history.undo).at(-1)
    if (!next) return false
    setHistory(redo
      ? { undo: [...history.undo, previous], redo: history.redo.slice(0, -1) }
      : { undo: history.undo.slice(0, -1), redo: [...history.redo, previous] })
    change(next)
    return true
  }

  const chosenIds = [...chosen].filter(id => positions.has(id) && !byId.get(id)?.synthetic)
  const allLocked = !!chosenIds.length && chosenIds.every(id => prefs.locked.has(id))
  function lock() {
    if (!chosenIds.length) return
    const locked = new Map(prefs.locked)
    for (const id of chosenIds) {
      if (allLocked) locked.delete(id)
      else {
        const { x, y } = restPositions.get(id)!
        locked.set(id, { x, y })
      }
    }
    if (allLocked) {
      const points = new Map(manual)
      for (const id of chosenIds) {
        const { x, y } = restPositions.get(id)!
        points.set(id, { x, y })
      }
      commit({ locked, positions: { ...prefs.positions, [prefs.mode]: points } })
    } else commit({ locked, positions: prefs.positions })
  }

  function rearrange(local: boolean) {
    let points: ReadonlyMap<string, Point> = noPoints
    if (local) {
      const branch = new Set(chosenIds)
      const next = new Map(manual)
      for (const id of manual.keys()) {
        let match: string | undefined = id
        while (match !== undefined && !branch.has(match)) match = source.get(match)?.parent
        if (match !== undefined) next.delete(id)
      }
      points = next
    }
    if (points.size !== manual.size) commit({ locked: prefs.locked, positions: { ...prefs.positions, [prefs.mode]: points } })
    if (!local) fit(boxBounds(layoutCanvas(projection.items, prefs.mode, prefs.locked, points).values()))
  }

  function found(item: CanvasItem) {
    if (blocked) return
    pendingTarget.current = { id: item.id, center: true }
    select(item.id)
    setGroupedSelection(undefined)
    setDisclosure(value => revealCanvasItem(source, currentRoot, grouping, value, item.id))
    setSearchOpen(false)
    setQuery('')
  }

  useLayoutEffect(() => {
    if (!reveal || !source.get(reveal.id)) return
    if (reveal.relatedId && localRoot) {
      pendingTarget.current = { id: reveal.id, center: true, relatedId: reveal.relatedId }
      setLocalRoot(undefined)
      setDisclosure(value => revealCanvasItem(source, root, grouping, value, reveal.id))
      return
    }
    const revealItem = revealCanvasItem(source, currentRoot, grouping, disclosure, reveal.id)
    pendingTarget.current = { id: reveal.id, center: true, relatedId: reveal.relatedId }
    setGroupedSelection(undefined)
    if (revealItem !== disclosure) setDisclosure(revealItem)
    else if (localRoot) {
      setLocalRoot(undefined)
      setDisclosure(value => revealCanvasItem(source, root, grouping, value, reveal.id))
    }
  }, [reveal])

  function showSearch() {
    if (searchOpen) {
      searchComposing.current = false
      setSearchOpen(false)
      searchReturn.current?.focus()
      return
    }
    searchReturn.current = document.activeElement instanceof HTMLElement ? document.activeElement : null
    setSearchOpen(true)
  }
  useLayoutEffect(() => { if (searchOpen) searchInput.current?.focus() }, [searchOpen])

  function focus(id = selected) {
    if (!id || byId.get(id)?.synthetic) return
    if (onFocus?.(id)) return
    const box = positions.get(id)
    if (!box) return
    if (!onFocus && source.children(id).length && (currentRoot !== id) && chosenIds.length <= 1) {
      setLocalRoot(id)
      return
    }
    const boxes = chosenIds.length > 1 ? chosenIds.map(key => positions.get(key)!) : [box]
    fit(boxBounds(boxes), .35)
  }

  function exit() {
    if (searchOpen) { showSearch(); return true }
    if (onDismissPreview?.()) return true
    if (editMode) { setEditMode(false); onAction?.('exit', selected); return true }
    if (localRoot) { setLocalRoot(undefined); return true }
    if (onExit?.()) return true
    if (groupedSelection) { setGroupedSelection(undefined); return true }
    return false
  }

  function choose(id: string, multi: boolean) {
    if (!multi) {
      select(id)
      setGroupedSelection(undefined)
      return
    }
    const next = new Set(chosen)
    if (!next.delete(id)) { next.add(id); select(id) }
    else if (id === selected && next.size > 0) select([...next].at(-1)!)
    setGroupedSelection(next)
  }

  function toggleBranch(id: string) {
    setDisclosure(previous => {
      if (!previous.opened.has(id)) return previous
      const opened = new Set(previous.opened)
      opened.delete(id)
      return { ...previous, opened }
    })
    if (expanded(id) || !disclosure.opened.has(id)) toggle?.(id)
  }

  function eventPoint(event: { clientX: number; clientY: number }) {
    const rect = viewport.current!.getBoundingClientRect()
    return { x: event.clientX - rect.left, y: event.clientY - rect.top }
  }

  function pointerDown(event: PointerEvent<HTMLDivElement>) {
    if (event.button !== 0 && event.button !== 1 || gesture.current) return
    suppressClick.current = false
    const target = (event.target as Element).closest<HTMLButtonElement>('[data-node-id]')
    const id = target?.dataset.nodeId
    if (id && (blocked || event.metaKey || event.ctrlKey || event.shiftKey || prefs.locked.has(id))) return
    if (!target && (event.target as Element).closest('button')) return
    if (!target) viewport.current?.focus({ preventScroll: true })
    const kind = id ? 'move' : event.shiftKey && !blocked ? 'box' : 'pan'
    const ids = id ? (chosen.has(id) ? chosenIds : [id]).filter(key => !prefs.locked.has(key)) : []
    gesture.current = { pointerId: event.pointerId, origin: eventPoint(event), camera: cameraRef.current, kind, ids, moved: false }
  }

  function pointerMove(event: PointerEvent<HTMLDivElement>) {
    const current = gesture.current
    if (!current || event.pointerId !== current.pointerId) return
    const point = eventPoint(event)
    const dx = point.x - current.origin.x, dy = point.y - current.origin.y
    if (!current.moved && Math.hypot(dx, dy) < 4) return
    if (!current.moved) {
      current.moved = true
      event.currentTarget.setPointerCapture?.(event.pointerId)
      setDragging(true)
    }
    if (current.kind === 'pan') {
      setView({ ...current.camera, x: current.camera.x + dx, y: current.camera.y + dy })
    } else if (current.kind === 'box') {
      current.area = { x: Math.min(point.x, current.origin.x), y: Math.min(point.y, current.origin.y), w: Math.abs(dx), h: Math.abs(dy) }
      setDrag({ area: current.area })
    } else {
      current.delta = { x: dx / current.camera.scale, y: dy / current.camera.scale }
      setDrag({ ids: current.ids, delta: current.delta })
    }
  }

  function pointerEnd(cancel: boolean) {
    const current = gesture.current
    if (!current) return
    gesture.current = null
    suppressClick.current = current.moved
    setDragging(false)
    setDrag(undefined)
    if (cancel && current.kind === 'pan' && current.moved) setView(current.camera)
    if (cancel || !current.moved || blocked) return
    if (current.area) {
      const { x, y, w, h } = current.area
      const { x: dx, y: dy, scale } = current.camera
      const ids = index({ x: (x - dx) / scale, y: (y - dy) / scale, w: w / scale, h: h / scale })
        .filter(id => !byId.get(id)?.synthetic)
      if (ids.length) select(ids[0]!)
      setGroupedSelection(new Set(ids))
    } else if (current.delta && current.ids.length) {
      const { x, y } = current.delta
      const points = new Map(manual)
      for (const id of current.ids) {
        const box = restPositions.get(id)
        if (box) points.set(id, { x: box.x + x, y: box.y + y })
      }
      if (current.ids.length === 1 && !chosen.has(current.ids[0]!)) choose(current.ids[0]!, false)
      commit({ locked: prefs.locked, positions: { ...prefs.positions, [prefs.mode]: points } })
    }
  }

  function navigate(id: string, key: string) {
    const node = byId.get(id)
    const box = positions.get(id)
    if (!node || !box) return false
    if (key === 'ArrowRight' && toggle && source.children(id).length && !expanded(id) && !disclosure.opened.has(id)) {
      toggleBranch(id)
      return true
    }
    const horizontally = key === 'ArrowLeft' || key === 'ArrowRight'
    const sign = key === 'ArrowLeft' || key === 'ArrowUp' ? -1 : 1
    let distance = Infinity
    let target: string | undefined
    for (const item of projection.items) {
      if (item.id === id || item.synthetic) continue
      const next = positions.get(item.id)!
      const dx = next.x + next.w / 2 - box.x - box.w / 2, dy = next.y + next.h / 2 - box.y - box.h / 2
      const along = sign * (horizontally ? dx : dy), across = horizontally ? dy : dx
      if (along <= 1) continue
      const score = along + Math.abs(across) * 2
      if (score < distance) { target = item.id; distance = score }
    }
    if (!target) return false
    pendingTarget.current = { id: target }
    if (onMove) {
      setGroupedSelection(undefined)
      onMove(target)
    } else choose(target, false)
    return true
  }

  function keyDown(event: KeyboardEvent<HTMLDivElement>) {
    if (event.defaultPrevented || event.nativeEvent.isComposing || event.keyCode === 229) return
    const mod = event.metaKey || event.ctrlKey
    const isInput = (event.target as Element).closest('input,textarea,select,[contenteditable=true]')
    if (event.key === 'Escape') {
      if (gesture.current) pointerEnd(true)
      else if (!exit()) return
      event.preventDefault()
      event.stopPropagation()
      return
    }
    if (isInput || event.altKey) return
    const key = event.code.startsWith('Digit') && event.shiftKey ? event.code.slice(5) :
      event.code === 'Space' || event.key === ' ' ? 'Space' :
      event.code === 'Slash' && event.shiftKey ? '/' : event.key.length === 1 ? event.key.toUpperCase() : event.key
    const shortcut = (mod ? 'Mod+' : '') + (event.shiftKey ? 'Shift+' : '') + key
    const node = (event.target as Element).closest<HTMLElement>('[data-node-id]')?.dataset.nodeId
    const id = node ?? selected
    const action = prefs.shortcuts
    if (shortcut === action.search) showSearch()
    else if (shortcut === action.fit) fit()
    else if (shortcut === action.focus && id) focus(id)
    else if (!blocked && (shortcut === 'Mod+Z' || shortcut === 'Mod+Shift+Z') && undoRedo(event.shiftKey)) {}
    else if (!blocked && id && node && onAction && shortcut === action.rename) onAction('rename', id)
    else if (!blocked && id && node && onPreview && shortcut === action.preview) onPreview(id)
    else if (!blocked && id && node && onAction && shortcut === action.preview) onAction('preview', id)
    else if (!blocked && id && node && onAction && editMode && (shortcut === 'Tab' || shortcut === 'Enter')) {
      onAction(shortcut === 'Tab' ? 'child' : 'sibling', id)
    } else if (shortcut === 'Shift+Enter' && id) focus(id)
    else if (!blocked && node && !mod && !event.shiftKey && /^Arrow(Left|Right|Up|Down)$/.test(key) && navigate(node, key)) {}
    else return
    event.preventDefault()
    event.stopPropagation()
  }

  function activate(item: CanvasItem) {
    const page = projection.pageActions.get(item.id)
    if (page) {
      if (page.target) pendingTarget.current = { id: page.target, center: true }
      setDisclosure(previous => ({ ...previous, pages: new Map(previous.pages).set(page.owner, page.page) }))
    } else if (item.synthetic?.kind === 'group') {
      setDisclosure(previous => {
        const groups = new Set(previous.groups)
        if (!groups.delete(item.id)) groups.add(item.id)
        return { ...previous, groups }
      })
    }
  }

  const visibleItems = [...visible].flatMap(id => byId.get(id) ?? [])
  const order = visibleItems.find(item => item.id === selected) ?? visibleItems.find(item => !item.synthetic)
  const clusters = new Map<string, { box: Box; count: number }>()
  const simplified = camera.scale < .45 && visibleItems.length > 10
  const display = simplified ? visibleItems.filter(item => {
    if (item.synthetic || item.id === selected || item.id === currentRoot ||
      item.id === relationOrigin || item.id === relationTarget) return true
    const box = positions.get(item.id)!
    const key = Math.floor((box.x + box.w / 2) * camera.scale / 130) + ',' + Math.floor((box.y + box.h / 2) * camera.scale / 52)
    const cluster = clusters.get(key)
    if (cluster) { cluster.box = boxBounds([cluster.box, box]); cluster.count++ }
    else clusters.set(key, { box, count: 1 })
    return false
  }) : visibleItems

  return <div className="fw-canvas" role="region" aria-label={label} onKeyDown={keyDown}>
    <div className="fw-canvas-viewport" ref={viewport} tabIndex={0} aria-label={label}
      data-dragging={dragging} data-simplified={camera.scale < .7}
      onPointerDown={pointerDown} onPointerMove={pointerMove} onPointerUp={() => pointerEnd(false)}
      onPointerCancel={() => pointerEnd(true)} onLostPointerCapture={() => pointerEnd(true)}>
      <div className="fw-canvas-plane" style={{ transform: `translate(${camera.x}px,${camera.y}px) scale(${camera.scale})` }}>
        {renderEdges?.(positions, display, new Set(display.map(item => item.id)), chosen)}
        {display.map(item => {
          const box = positions.get(item.id)!
          if (item.synthetic) {
            const { synthetic } = item
            const kind = synthetic.kind === 'group' ? synthetic.expanded ? t.collapse : t.expand
              : synthetic.step > 0 ? t.next : t.previous
            const Icon = synthetic.kind === 'group' ? synthetic.expanded ? ChevronDown : Layers : synthetic.step > 0 ? ChevronRight : ChevronLeft
            const name = synthetic.kind === 'group' ? item.label || t.other : kind
            return <button type="button" key={item.id} className="fw-canvas-synthetic" aria-label={`${name} · ${synthetic.count} ${t.available}`}
              aria-expanded={synthetic.kind === 'group' ? synthetic.expanded : undefined}
              ref={element => {
                if (element) nodeRefs.current.set(item.id, element)
                else nodeRefs.current.delete(item.id)
              }}
              style={{ left: box.x, top: box.y, width: box.w, height: box.h }} onClick={() => activate(item)}>
              <Icon aria-hidden="true"/><bdi>{name}</bdi><small>{synthetic.count}</small>
            </button>
          }
          const button: NodeButton = {
            type: 'button', 'aria-pressed': chosen.has(item.id), 'data-node-id': item.id, tabIndex: order?.id === item.id ? 0 : -1,
            disabled: blocked, onFocus: () => {
              if (!intersects(box, area)) center({ x: box.x + box.w / 2, y: box.y + box.h / 2 })
            }, onClick: (event: MouseEvent<HTMLButtonElement>) => {
              if (suppressClick.current && event.detail > 0) { suppressClick.current = false; return }
              choose(item.id, event.metaKey || event.ctrlKey)
            },
            ref: element => {
              if (element) nodeRefs.current.set(item.id, element)
              else nodeRefs.current.delete(item.id)
              activeRef?.(element, item.id)
            },
          }
          return <div className="fw-canvas-item" key={item.id} data-position-locked={prefs.locked.has(item.id)}>
            {prefs.mode === 'timeline' && camera.scale >= .7 && <small className="fw-canvas-date" style={{ left: box.x - 136, top: box.y }}>
              {item.date === undefined ? t.noDate : localizedDate(item.date, language)}
            </small>}
            {renderItem(item, box, button, !!(item.id === currentRoot || expanded(item.id) || disclosure.opened.has(item.id)), () => toggleBranch(item.id))}
          </div>
        })}
        {[...clusters].map(([id, { box, count }]) => <button key={id} className="fw-canvas-synthetic fw-canvas-cluster"
          type="button" aria-label={`${t.zoomCluster} · ${count} ${t.available}`}
          style={{ left: box.x + box.w / 2, top: box.y + box.h / 2, transform: `translate(-50%, -50%) scale(${1 / camera.scale})` }}
          onClick={() => fit(box, .6)}><Layers aria-hidden="true"/>{count}</button>)}
      </div>
      {drag?.area && <div className="fw-canvas-box" aria-hidden="true"
        style={{ left: drag.area.x, top: drag.area.y, width: drag.area.w, height: drag.area.h }}/>}
    </div>
    <CanvasTools {...{ t, prefs, groupings, blocked, allLocked, change, zoom, fit, focus, lock, rearrange, searchOpen }}
      scale={camera.scale} minScale={minScale} hasSelection={chosenIds.length > 0} canPreview={!!onPreview || !!onAction} canEdit={!!onAction} editMode={editMode}
      undoable={history.undo.length > 0} redoable={history.redo.length > 0} focused={!!localRoot || !!onExit}
      exit={exit} search={showSearch} history={undoRedo} edit={() => {
        setEditMode(value => !value)
        if (selected) nodeRefs.current.get(selected)?.focus()
      }}/>
    {prefs.minimap && positions.size > 1 && <Minimap {...{ t, bounds, view: area, center }} positions={restPositions}/>}
    {searchOpen && <form className="fw-canvas-search" onSubmit={event => {
      event.preventDefault()
      if (searchComposing.current || !query.trim()) return
      const match = (deferredQuery === query ? matches : source.search?.(query, currentRoot))?.[0]
      if (match) found(match)
    }}>
      <div>
        <input type="search" aria-label={t.localSearch} ref={searchInput} value={query} onChange={event => setQuery(event.target.value)}
          onCompositionStart={() => { searchComposing.current = true }} onCompositionEnd={() => { searchComposing.current = false }}/>
        <button type="submit" aria-label={t.searchSubmit} title={t.searchSubmit} disabled={blocked || !query.trim()}><Search/></button>
        <button type="button" aria-label={t.close} onClick={showSearch}><X/></button>
      </div>
      {!!deferredQuery.trim() && (matches.length
        ? <ul aria-label={t.matches}>{matches.map(item => <li key={item.id}>
          <button type="button" title={item.label} disabled={blocked} onClick={() => found(item)}><bdi>{item.label}</bdi></button>
        </li>)}</ul>
        : <p role="status">{t.noResults}</p>)}
    </form>}
    {saveFailed && <div className="fw-canvas-save-error" role="status">
      {t.saveError}<button type="button" onClick={save}>{t.retry}</button>
    </div>}
    {chosen.size > 1 && <output className="fw-canvas-selected" aria-live="polite">{t.selectCount} {chosen.size}</output>}
  </div>
}
