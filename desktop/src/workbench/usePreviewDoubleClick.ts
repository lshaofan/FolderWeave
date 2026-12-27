import { useLayoutEffect, useRef, type MouseEvent } from 'react'
import type { HubDirEntry } from '../bridge/hub'

// 首击打开侧览后，第二击可能落在抽屉里或重排后的另一行。只接续浏览器判定的同一次双击。
export function usePreviewDoubleClick(revision: number, open: (folderId: string, entry: HubDirEntry) => void,
  current: (folderId: string, entry: HubDirEntry) => boolean) {
  const first = useRef<{
    x: number; y: number; time: number; origin: Element; crossed: boolean
    folderId: string; entry: HubDirEntry; valid: () => boolean
  } | null>(null)
  const clear = () => { first.current = null }
  useLayoutEffect(() => {
    clear()
    window.addEventListener('blur', clear)
    window.addEventListener('keydown', clear, true)
    window.addEventListener('folderweave-hub-roots-changed', clear)
    document.addEventListener('visibilitychange', clear)
    return () => {
      window.removeEventListener('blur', clear)
      window.removeEventListener('keydown', clear, true)
      window.removeEventListener('folderweave-hub-roots-changed', clear)
      document.removeEventListener('visibilitychange', clear)
    }
  }, [revision])
  const plain = (e: MouseEvent) => !e.ctrlKey && !e.altKey && !e.metaKey && !e.shiftKey && e.button === 0
  function begin(e: MouseEvent, folderId: string, entry: HubDirEntry, valid: () => boolean) {
    if (e.detail !== 1 || !plain(e) || entry.kind !== 'file') return
    first.current = { x: e.clientX, y: e.clientY, time: e.timeStamp, origin: e.currentTarget,
      entry, folderId, valid, crossed: false }
  }
  function capture(e: MouseEvent) {
    const saved = first.current
    if (!saved) return
    const target = e.target instanceof Element ? e.target : null
    const listing = saved.origin.closest('.hub-thumbs-scroll')
    const crossedRow = target && listing?.contains(target) && !saved.origin.contains(target)
    if (!plain(e) || e.detail !== 2 || e.timeStamp - saved.time > 1500 || e.timeStamp < saved.time ||
        Math.abs(e.clientX - saved.x) > 8 || Math.abs(e.clientY - saved.y) > 8 ||
        !(crossedRow || target?.closest('.hub-preview-drawer'))) return clear()
    e.preventDefault()
    e.stopPropagation()
    if (e.type === 'click') {
      saved.crossed = true
      return
    }
    clear()
    if (saved.crossed && saved.origin.isConnected && saved.valid() && current(saved.folderId, saved.entry)) {
      open(saved.folderId, saved.entry)
    }
  }
  return { begin, capture }
}
