import { useLayoutEffect, useRef } from 'react'
import { dialogTabStops } from '../keyboard'

// 右键菜单卸载先于对话框挂载。保存菜单来源，避免取消时尝试聚焦已销毁的菜单项。
export function useCanvasEditorFocus(open: boolean, menuTrigger?: HTMLElement) {
  const panel = useRef<HTMLDivElement>(null)
  const menu = useRef<HTMLElement | undefined>(undefined)
  const origin = useRef<HTMLElement | null>(null)
  useLayoutEffect(() => { menu.current = menuTrigger }, [menuTrigger])
  const remember = (trigger?: HTMLElement) => {
    const previous = trigger ?? menu.current ?? document.activeElement
    origin.current = previous instanceof HTMLElement ? previous : null
  }
  useLayoutEffect(() => {
    const dialog = panel.current
    if (!open || !dialog) {
      const previous = origin.current
      origin.current = null
      if (previous?.isConnected) {
        const target = previous.matches('.hub-pcanvas-folder-root')
          ? previous.querySelector<HTMLElement>('.hub-pcanvas-folder-toggle') : previous
        target?.focus({ preventScroll: true })
      }
      return
    }
    // 未确认回执时操作按钮在工作台的告警中。只有这组决策可以临时加入焦点循环。
    const frame = dialog.closest('.hub-main-frame')
    const retry = () => frame?.querySelector<HTMLElement>('[data-save-decision]')
    const stops = () => {
      const alert = retry()
      const choices = dialogTabStops(dialog)
      if (alert) choices.push(...dialogTabStops(alert))
      return choices
    }
    const allowed = (target: EventTarget | null) => target instanceof Node &&
      (dialog.contains(target) || retry()?.contains(target))
    const recover = () => (stops()[0] ?? dialog).focus({ preventScroll: true })
    const focus = (event: FocusEvent) => {
      if (!allowed(event.target)) recover()
    }
    const key = (event: KeyboardEvent) => {
      if (event.isComposing || event.keyCode === 229 || event.defaultPrevented) return
      if (event.key === 'Tab' && !event.altKey && !event.metaKey && !event.ctrlKey) {
        event.preventDefault()
        const choices = stops()
        const active = choices.indexOf(document.activeElement as HTMLElement)
        const next = event.shiftKey ? (active <= 0 ? choices.length - 1 : active - 1) : active + 1
        const target = choices[next] ?? choices[0] ?? dialog
        target.focus()
      } else if ((event.key === 'Enter' || event.key === ' ') && !allowed(event.target)) {
        event.preventDefault()
        event.stopPropagation()
        recover()
      }
    }
    window.addEventListener('keydown', key, true)
    window.addEventListener('focusin', focus, true)
    if (!allowed(document.activeElement)) recover()
    return () => {
      window.removeEventListener('keydown', key, true)
      window.removeEventListener('focusin', focus, true)
    }
  }, [open])
  return { panel, remember }
}
