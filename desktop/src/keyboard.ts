import type { KeyboardEvent } from 'react'

export function navigateList(e: KeyboardEvent<HTMLElement>, selector = 'button') {
  if (e.nativeEvent.isComposing || e.altKey || e.ctrlKey || e.metaKey || e.shiftKey) return
  const items = [...e.currentTarget.querySelectorAll<HTMLElement>(selector)]
  if (!items.length) return
  const index = items.indexOf(e.target as HTMLElement)
  const target = {
    Home: 0, End: items.length - 1,
    ArrowDown: (index + 1) % items.length,
    ArrowUp: index < 1 ? items.length - 1 : index - 1,
  }[e.key]
  if (target !== undefined) {
    e.preventDefault()
    items[target]?.focus()
  }
}
