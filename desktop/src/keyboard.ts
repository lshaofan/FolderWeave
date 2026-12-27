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

// 每次按键重新取可用控件。提交中按钮会禁用，保存重试也可能动态出现。
export function dialogTabStops(panel: HTMLElement) {
  return [...panel.querySelectorAll<HTMLElement>(
    'button, input, select, textarea',
  )].filter(element => element.tabIndex >= 0 && !element.matches(':disabled') && !element.closest('[hidden], [inert]') &&
    !(element instanceof HTMLInputElement && element.type === 'hidden'))
}
