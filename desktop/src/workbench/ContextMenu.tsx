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
      onSelect?: () => void
      children?: ContextMenuItem[]
    }

type ContextMenuProps = {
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
  const [flipLeft, setFlipLeft] = useState(false)
  const panelRef = useRef<HTMLDivElement | null>(null)

  return (
    <div
      ref={panelRef}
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
            onMouseEnter={e => {
              if (hasChildren && !item.disabled) {
                const rect = e.currentTarget.getBoundingClientRect()
                setFlipLeft(rect.right + 210 > window.innerWidth)
                setOpenSubId(item.id)
              } else {
                setOpenSubId(null)
              }
            }}
          >
            <button
              type="button"
              role="menuitem"
              disabled={item.disabled}
              className={`hub-ctx-item ${item.danger ? 'hub-ctx-item--danger' : ''} ${
                isOpen ? 'hub-ctx-item--active' : ''
              }`}
              onClick={e => {
                e.stopPropagation()
                if (item.disabled) return
                if (hasChildren) {
                  setOpenSubId(prev => (prev === item.id ? null : item.id))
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
              <div className={`hub-ctx-subpos ${flipLeft ? 'hub-ctx-subpos--left' : ''}`}>
                <MenuPanel items={item.children} onClose={onClose} isSubmenu />
              </div>
            )}
          </div>
        )
      })}
    </div>
  )
}

export function ContextMenu({ x, y, items, onClose }: ContextMenuProps) {
  const rootRef = useRef<HTMLDivElement | null>(null)
  const [pos, setPos] = useState({ left: x, top: y })

  useLayoutEffect(() => {
    const el = rootRef.current
    if (!el) return
    const rect = el.getBoundingClientRect()
    const pad = 10
    const nextLeft = Math.max(pad, Math.min(x, window.innerWidth - rect.width - pad))
    const nextTop = Math.max(pad, Math.min(y, window.innerHeight - rect.height - pad))
    setPos({ left: nextLeft, top: nextTop })
  }, [x, y, items.length])

  useEffect(() => {
    const handlePointerDown = (e: MouseEvent) => {
      if (rootRef.current && !rootRef.current.contains(e.target as Node)) {
        onClose()
      }
    }
    const handleKeyDown = (e: KeyboardEvent) => {
      if (e.key === 'Escape') {
        e.preventDefault()
        onClose()
      }
    }
    const handleResize = () => onClose()
    window.addEventListener('mousedown', handlePointerDown, true)
    window.addEventListener('keydown', handleKeyDown)
    window.addEventListener('resize', handleResize)
    return () => {
      window.removeEventListener('mousedown', handlePointerDown, true)
      window.removeEventListener('keydown', handleKeyDown)
      window.removeEventListener('resize', handleResize)
    }
  }, [onClose])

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
