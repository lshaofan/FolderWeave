import { shortcutLabel, shortcutOptions } from '../canvas/preferences'

export { shortcutLabel }

export const defaultBindings = {
  search: 'Mod+K', commands: 'Mod+Shift+P', quick: 'Mod+P', find: 'Mod+F', create: 'Mod+N',
  open: 'Mod+O', settings: 'Mod+,', switch: 'Mod+Shift+J', restore: 'Mod+Shift+T',
} as const
export type ShortcutAction = keyof typeof defaultBindings
export type Bindings = Record<ShortcutAction, string>
export const shortcutActions = Object.keys(defaultBindings) as ShortcutAction[]

const canvasBindings = new Set([...Object.values(shortcutOptions).flat(), 'Mod+K', 'Mod+Z', 'Mod+Shift+Z'])
const reserved = new Set([
  'Mod+A', 'Mod+C', 'Mod+H', 'Mod+M', 'Mod+Q', 'Mod+S', 'Mod+V', 'Mod+W', 'Mod+X', 'Mod+Y',
  'Mod+Shift+C', 'Mod+Shift+Q', 'Mod+Shift+S', 'Mod+Shift+V', 'Mod+Shift+W',
  ...Array.from({ length: 10 }, (_, digit) => 'Mod+' + digit),
  ...Array.from({ length: 10 }, (_, digit) => 'Mod+Shift+' + digit),
])

export function readChord(event: KeyboardEvent) {
  if (event.isComposing || event.keyCode === 229 || event.repeat || event.altKey ||
    event.metaKey === event.ctrlKey || event.getModifierState?.('AltGraph')) return null
  const key = event.key.length === 1 ? event.key.toUpperCase() : event.key
  return 'Mod+' + (event.shiftKey ? 'Shift+' : '') + key
}

export function allowedBinding(action: ShortcutAction, value: unknown): value is string {
  return typeof value === 'string' && /^Mod\+(?:Shift\+)?[A-Z0-9,]$/.test(value) && !reserved.has(value) &&
    (!canvasBindings.has(value) || value === defaultBindings[action])
}

export function bindingIssue(action: ShortcutAction, value: string, bindings: Bindings) {
  if (!allowedBinding(action, value)) return 'reserved'
  if (shortcutActions.some(other => other !== action && bindings[other] === value)) return 'conflict'
  return null
}

export function isEditable(target: EventTarget | null) {
  return target instanceof Element && !!target.closest(
    'input, textarea, select, [contenteditable]:not([contenteditable="false"]), [role="textbox"]',
  )
}

function isPlainSearchField(target: EventTarget | null) {
  return target instanceof HTMLInputElement && ['search', 'text'].includes(target.type)
}

export function shortcutAction(event: KeyboardEvent, bindings: Bindings) {
  if (event.defaultPrevented) return
  const value = readChord(event)
  const action = value ? shortcutActions.find(key => bindings[key] === value) : undefined
  if (isEditable(event.target) && !(action === 'search' && isPlainSearchField(event.target))) return
  return action
}
