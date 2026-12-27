import { useLayoutEffect, useRef, useState, type RefObject } from 'react'
import { ChevronRight } from 'lucide-react'
import type { HubTodo } from '../bridge/hub'

export const todoRow = (id: string) => ({ 'data-todo-row': id, tabIndex: 0, 'aria-keyshortcuts': 'Space' })

export function TodoEntry({ todo, zh }: { todo: HubTodo; zh: boolean }) {
  return <button type="button" className="hub-icon-btn hub-todo-entry" data-todo-open=""
    aria-label={(zh ? '查看详情 ' : 'View details ') + todo.title}
    title={zh ? '查看详情（空格）' : 'View details (Space)'}>
    <ChevronRight size={15} />
  </button>
}

type Entry = { id: string; row: HTMLElement; index: number; scroll: number }
const rowOf = (el: EventTarget | null) => el instanceof Element ? el.closest<HTMLElement>('[data-todo-row]') : null

export function useTodoEntry(frame: RefObject<HTMLElement | null>, todos: HubTodo[], blocked: boolean, zh: boolean) {
  const [entry, setEntry] = useState<Entry>()
  const restore = useRef<Entry>(undefined)
  const todo = entry && todos.find(t => t.id === entry.id)
  const leave = (back = true) => {
    if (frame.current?.querySelector('.hub-todo-detail[data-search-dirty=true]') &&
        !window.confirm(zh ? '放弃未保存的待办更改？' : 'Discard unsaved todo changes?')) return false
    if (back) restore.current = entry
    setEntry(undefined)
    return true
  }
  useLayoutEffect(() => {
    const root = frame.current
    if (!root) return
    if (entry && !todo) { restore.current = entry; setEntry(undefined); return }
    const rows = () => Array.from(root.querySelectorAll<HTMLElement>('[data-todo-row]'))
    if (!entry && restore.current) {
      const old = restore.current
      restore.current = undefined
      root.scrollTop = old.scroll
      const list = rows()
      const next = old.row.isConnected && old.row.dataset.todoRow === old.id ? old.row :
        list.find(el => el.dataset.todoRow === old.id) ?? list[Math.min(old.index, list.length - 1)]
      const destination = next ?? root
      destination.focus({preventScroll:true})
      next?.scrollIntoView?.({block:'nearest',inline:'nearest'})
    }
    if (blocked) return
    let hovered: HTMLElement | null = null
    const hover = (e: MouseEvent) => { hovered = rowOf(e.target) }
    const out = (e: MouseEvent) => { hovered = rowOf(e.relatedTarget) }
    const open = (row: HTMLElement) => {
      const id = row.dataset.todoRow
      if (!id || !todos.some(t=>t.id===id) || !root.contains(row) || root.querySelector('[aria-modal=true], [role=menu], .hub-transfer')) return
      setEntry({ row, id, index:rows().indexOf(row), scroll:root.scrollTop })
    }
    const click = (e: MouseEvent) => {
      if (entry || !(e.target instanceof Element) || !e.target.closest('[data-todo-open]')) return
      const row = rowOf(e.target)
      if (row) { e.stopPropagation(); open(row) }
    }
    const key = (e: KeyboardEvent) => {
      if (e.defaultPrevented || e.isComposing || e.keyCode === 229 || e.altKey || e.metaKey || e.ctrlKey || e.shiftKey || e.repeat) return
      if (entry) {
        if (e.key === 'Escape') { e.preventDefault(); e.stopImmediatePropagation(); leave() }
        return
      }
      if (e.key !== ' ') return
      const target = e.target instanceof Element && e.target !== document.body ? e.target : document.activeElement
      if (target?.closest('button,input,textarea,select,a,summary,[contenteditable],[role=button],[role=menuitem],[role=checkbox],[role=dialog]')) return
      const row = rowOf(target) ?? hovered
      if (!row || !root.contains(row)) return
      e.preventDefault()
      e.stopImmediatePropagation()
      open(row)
    }
    root.addEventListener('mouseover', hover)
    root.addEventListener('mouseout', out)
    root.addEventListener('click', click, true)
    window.addEventListener('keydown', key, true)
    return () => {
      root.removeEventListener('mouseover', hover)
      root.removeEventListener('mouseout', out)
      root.removeEventListener('click', click, true)
      window.removeEventListener('keydown', key, true)
    }
  }, [blocked, entry, frame, todo, todos, zh])
  return { todo, leave }
}
