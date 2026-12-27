import { useEffect, useLayoutEffect, useRef, useState, type ReactNode } from 'react'
import { Check, ChevronRight } from 'lucide-react'

export type ContextMenuItem =
  | { type: 'divider'; id: string }
  | {
      type?: 'item'
      id: string
      label: string
      icon?: ReactNode
      swatch?: string
      shortcut?: string
      badge?: string
      checked?: boolean
      danger?: boolean
      disabled?: boolean
      requiresRoot?: string
      onSelect?: () => void
      children?: ContextMenuItem[]
    }

export type FocusScroll = { stage: HTMLElement; left: number; top: number }
type ContextMenuProps = {
  focusScroll?: FocusScroll
  trigger?: HTMLElement
  x: number
  y: number
  items: ContextMenuItem[]
  onClose: () => void
}

function MenuPanel({
  items,
  onClose,
  isSubmenu = false,
}: {
  items: ContextMenuItem[]
  onClose: () => void
  isSubmenu?: boolean
}) {
  const [openSubId, setOpenSubId] = useState<string | null>(null)
  const panelRef = useRef<HTMLDivElement | null>(null)

  useLayoutEffect(() => {
    const panel = panelRef.current
    if (!isSubmenu || !panel?.parentElement) return
    const anchor = panel.parentElement.getBoundingClientRect()
    const { width, height } = panel.getBoundingClientRect()
    const left = anchor.right + width + 10 > window.innerWidth ? anchor.left - width : anchor.right
    panel.style.left = Math.max(10, left) + 'px'
    panel.style.top = Math.max(10, Math.min(anchor.top - 5, window.innerHeight - height - 10)) + 'px'
  }, [isSubmenu, items])

  return (
    <div
      ref={panelRef}
      onScroll={() => setOpenSubId(null)}
      className={`hub-ctx-menu ${isSubmenu ? 'hub-ctx-submenu' : ''}`}
      role="menu"
      onContextMenu={e => e.preventDefault()}
    >
      {items.map(item => {
        if (item.type === 'divider') {
          return <div key={item.id} className="hub-ctx-divider" role="separator" />
        }
        const hasChildren = Boolean(item.children && item.children.length > 0)
        const isOpen = hasChildren && openSubId === item.id
        return (
          <div
            key={item.id}
            className="hub-ctx-item-wrap"
            onMouseEnter={() => {
              if (hasChildren && !item.disabled) {
                setOpenSubId(item.id)
              } else {
                setOpenSubId(null)
              }
            }}
          >
            <button
              type="button"
              role="menuitem"
              aria-haspopup={hasChildren ? 'menu' : undefined}
              aria-expanded={hasChildren ? isOpen : undefined}
              disabled={item.disabled}
              className={`hub-ctx-item ${item.danger ? 'hub-ctx-item--danger' : ''} ${
                isOpen ? 'hub-ctx-item--active' : ''
              }`}
              onMouseDown={e => {
                // macOS WebKit 默认把焦点移给外层可聚焦画布，触发外部 focusin 提前卸载菜单。
                if (e.button !== 0) return
                e.preventDefault()
                e.currentTarget.focus({ preventScroll: true })
              }}
              onClick={e => {
                e.stopPropagation()
                if (item.disabled) return
                if (hasChildren) {
                  setOpenSubId(item.id)
                  return
                }
                item.onSelect?.()
                onClose()
              }}
            >
              <span className="hub-ctx-item-left">
                {item.swatch ? (
                  <span
                    className="hub-ctx-swatch"
                    style={{ background: item.swatch }}
                    aria-hidden="true"
                  />
                ) : item.icon ? (
                  <span className="hub-ctx-icon" aria-hidden="true">{item.icon}</span>
                ) : (
                  <span className="hub-ctx-icon" aria-hidden="true" />
                )}
                <span className="hub-ctx-label">{item.label}</span>
              </span>
              <span className="hub-ctx-item-right">
                {item.checked && <Check size={13} className="hub-ctx-check" />}
                {item.badge && <span className="hub-ctx-badge">{item.badge}</span>}
                {item.shortcut && <span className="hub-ctx-shortcut">{item.shortcut}</span>}
                {hasChildren && <ChevronRight size={13} className="hub-ctx-arrow" />}
              </span>
            </button>
            {isOpen && item.children && (
              <MenuPanel items={item.children} onClose={onClose} isSubmenu />
            )}
          </div>
        )
      })}
    </div>
  )
}

export function ContextMenu({ x, y, items, onClose, trigger, focusScroll }: ContextMenuProps) {
  const rootRef = useRef<HTMLDivElement | null>(null)
  const [pos, setPos] = useState({ left: x, top: y })

  useLayoutEffect(() => {
    const el = rootRef.current
    if (!el) return
    const previous = trigger ?? document.activeElement
    el.querySelector<HTMLElement>('[role="menuitem"]:not(:disabled)')?.focus({ preventScroll: true })
    const rect = el.getBoundingClientRect()
    const pad = 10
    const nextLeft = Math.max(pad, Math.min(x, window.innerWidth - rect.width - pad))
    const nextTop = Math.max(pad, Math.min(y, window.innerHeight - rect.height - pad))
    setPos({ left: nextLeft, top: nextTop })
    return () => {
      if (previous instanceof HTMLElement && previous.isConnected && el.contains(document.activeElement)) {
        previous.focus({ preventScroll: true })
      }
    }
  }, [x, y, items.length, trigger])

  useEffect(() => {
    let dismissTimer: number | undefined
    const cancelDismiss = () => {
      window.clearTimeout(dismissTimer)
      dismissTimer = undefined
    }
    const close = () => {
      cancelDismiss()
      onClose()
    }
    const inside = (event: Event) => rootRef.current !== null && event.composedPath().includes(rootRef.current)
    let queued = focusScroll
    const closeOutside = (event: Event) => {
      // 键盘聚焦已把画布滚到触发点时，第一次 scroll 可能晚于菜单挂载。
      // 仅收下这一条位置未变的回执，其余滚动、滚轮及鼠标操作仍立即关闭。
      if (queued && event.type === 'scroll' && event.target === queued.stage) {
        const { stage, left, top } = queued
        queued = undefined
        if (stage.scrollLeft === left && stage.scrollTop === top) return
      }
      if (!inside(event)) close()
    }
    const scheduleDismiss = () => {
      // 给鼠标跨过主菜单与子菜单的空隙留出时间，连续移动不延长等待。
      dismissTimer ??= window.setTimeout(close, 280)
    }
    const handleMove = (event: MouseEvent) => {
      if (inside(event)) cancelDismiss()
      else scheduleDismiss()
    }
    const handleKeyDown = (event: KeyboardEvent) => {
      if (event.key === 'Escape') {
        event.preventDefault()
        event.stopPropagation()
        close()
      } else if (['Control', 'Meta', 'Shift', 'Alt'].includes(event.key)) {
        return
      } else if (inside(event) && ['Tab', 'Enter', ' '].includes(event.key)) {
        cancelDismiss()
        event.stopPropagation()
      } else {
        close()
      }
    }
    const controller = new AbortController()
    const options = { capture: true, signal: controller.signal }
    for (const type of ['pointerdown', 'mousedown', 'contextmenu', 'wheel', 'scroll', 'focusin', 'dragstart']) {
      window.addEventListener(type, closeOutside, options)
    }
    window.addEventListener('mousemove', handleMove, options)
    window.addEventListener('keydown', handleKeyDown, options)
    window.addEventListener('resize', close, { signal: controller.signal })
    window.addEventListener('blur', close, { signal: controller.signal })
    document.addEventListener('visibilitychange', close, options)
    // mouseleave 不冒泡。捕获阶段也会收到菜单覆盖原节点引发的离开，只有文档自身离开才应计时。
    document.documentElement.addEventListener('mouseleave', scheduleDismiss, { signal: controller.signal })
    return () => {
      controller.abort()
      cancelDismiss()
    }
  }, [onClose, x, y, focusScroll])

  return (
    <div
      ref={rootRef}
      className="hub-ctx-root"
      style={{ left: pos.left, top: pos.top }}
    >
      <MenuPanel items={items} onClose={onClose} />
    </div>
  )
}
