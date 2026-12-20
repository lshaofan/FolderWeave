import type { CanvasItem } from './layout'

export const groupModes = ['none', 'type', 'date', 'tag', 'version'] as const
export type GroupMode = typeof groupModes[number]
type Criterion = Exclude<GroupMode, 'none'>
export type CanvasSource = {
  get: (id: string) => CanvasItem | undefined
  children: (id?: string) => readonly string[]
  group?: (id: string, mode: Criterion) => string | undefined
  search?: (query: string, root?: string) => readonly CanvasItem[]
}
export type Disclosure = { pages: ReadonlyMap<string, number>; groups: ReadonlySet<string>; opened: ReadonlySet<string> }
export const emptyDisclosure: Disclosure = { pages: new Map(), groups: new Set(), opened: new Set() }
const batch = 48
const top = ':canvas-root'

type Group = { id: string; label: string; members: string[] }
type List = { kind: 'items'; ids: readonly string[] } |
  { kind: 'groups'; groups: Group[]; membership: ReadonlyMap<string, Group> }
const lists = new WeakMap<CanvasSource, Map<string, List>>()

function grouped(source: CanvasSource, owner: string | undefined, mode: GroupMode): List {
  const ids = source.children(owner)
  if (mode === 'none' || ids.length === 0) return { kind: 'items', ids }

  let cache = lists.get(source)
  if (!cache) { cache = new Map(); lists.set(source, cache) }
  const key = JSON.stringify([owner, mode])
  const cached = cache.get(key)
  if (cached) return cached

  const groups = new Map<string, Group>()
  const membership = new Map<string, Group>()
  for (const id of ids) {
    const label = source.group?.(id, mode) ?? ''
    let group = groups.get(label)
    if (!group) {
      group = { id: ':group:' + JSON.stringify([owner, mode, label]), label, members: [] }
      groups.set(label, group)
    }
    group.members.push(id)
    membership.set(id, group)
  }
  const list: List = { kind: 'groups', groups: [...groups.values()], membership }
  cache.set(key, list)
  return list
}

function parentLine(source: CanvasSource, id: string, root?: string) {
  const path: string[] = []
  const seen = new Set<string>()
  let next: string | undefined = id
  while (next !== undefined && next !== root && !seen.has(next)) {
    path.push(next)
    seen.add(next)
    next = source.get(next)?.parent
  }
  return next === root ? path.reverse() : null
}

export function revealCanvasItem(source: CanvasSource, root: string | undefined, mode: GroupMode, state: Disclosure, id: string): Disclosure {
  const path = parentLine(source, id, root)
  if (!path) return state
  const pages = new Map(state.pages), groups = new Set(state.groups), opened = new Set(state.opened)
  let owner = root
  for (const child of path) {
    if (owner !== undefined) opened.add(owner)
    const list = grouped(source, owner, mode)
    if (list.kind === 'items') {
      pages.set(owner ?? top, Math.max(0, Math.floor(list.ids.indexOf(child) / batch)))
    } else {
      const group = list.membership.get(child)
      if (group) {
        pages.set(owner ?? top, Math.floor(list.groups.indexOf(group) / batch))
        pages.set(group.id, Math.floor(group.members.indexOf(child) / batch))
        groups.add(group.id)
      }
    }
    owner = child
  }
  return { pages, groups, opened }
}

export function basicSearch(items: Iterable<CanvasItem>, query: string, within?: (id: string) => boolean) {
  const results: CanvasItem[] = []
  const needle = query.trim().toLocaleLowerCase()
  if (!needle) return results
  for (const item of items) {
    if (item.label.toLocaleLowerCase().includes(needle) && (!within || within(item.id))) results.push(item)
    if (results.length === 50) break
  }
  return results
}

type Page = { owner: string; page: number; target?: string }
type Projection = { items: CanvasItem[]; pageActions: Map<string, Page> }

export function projectCanvas(
  source: CanvasSource, root: string | undefined, mode: GroupMode, state: Disclosure,
  expanded: (id: string) => boolean,
  include?: readonly string[],
): Projection {
  const items: CanvasItem[] = []
  const pageActions = new Map<string, Page>()
  const stack: CanvasItem[] = []
  const seen = new Set<string>()
  const included = new Map<string, Set<string>>()

  function includeChild(owner: string | undefined, id: string) {
    const key = owner ?? top
    const children = included.get(key) ?? new Set<string>()
    children.add(id)
    included.set(key, children)
  }

  for (const id of include ?? []) {
    let owner = root
    for (const child of parentLine(source, id, root) ?? []) {
      const list = grouped(source, owner, mode)
      const group = list.kind === 'groups' ? list.membership.get(child) : undefined
      if (group) {
        includeChild(owner, group.id)
        includeChild(group.id, child)
      } else includeChild(owner, child)
      owner = child
    }
  }

  function applyPage<T>(owner: string | undefined, parent: string | undefined, entries: readonly T[],
    toItem: (entry: T) => CanvasItem | undefined, keyOf: (entry: T) => string) {
    const id = owner ?? top
    const last = Math.max(0, Math.ceil(entries.length / batch) - 1)
    const page = Math.max(0, Math.min(last, state.pages.get(id) ?? 0))
    const index = page * batch
    const next: CanvasItem[] = []

    function pager(step: -1 | 1, count: number) {
      const key = ':page:' + JSON.stringify([id, step])
      const item: CanvasItem = { id: key, label: '', parent, w: 200, h: 40, synthetic: { kind: 'page', step, count } }
      next.push(item)
      const nextPage = page + step
      const first = entries[nextPage * batch]
      pageActions.set(key, { owner: id, page: nextPage, target: first === undefined ? undefined : toItem(first)?.id })
    }

    if (page > 0) pager(-1, index)
    for (const entry of entries.slice(index, index + batch)) {
      const item = toItem(entry)
      if (item) next.push(item)
    }
    for (const extra of included.get(id) ?? []) {
      if (next.some(item => item.id === extra)) continue
      const entry = entries.find(candidate => keyOf(candidate) === extra)
      const item = entry === undefined ? undefined : toItem(entry)
      if (item) next.push(item)
    }
    if (page < last) pager(1, entries.length - index - batch)

    for (let index = next.length - 1; index >= 0; index--) stack.push(next[index]!)
  }

  function pushChildren(owner?: string) {
    const list = grouped(source, owner, mode)
    if (list.kind === 'items') applyPage(owner, owner, list.ids, source.get, id => id)
    else applyPage(owner, owner, list.groups, group => {
      const open = state.groups.has(group.id) || included.has(group.id)
      const item: CanvasItem & { group: Group } = {
        id: group.id, label: group.label, parent: owner, w: 200, h: 40, group,
        synthetic: { kind: 'group', count: group.members.length, expanded: open },
      }
      return item
    }, group => group.id)
  }

  if (root !== undefined) {
    const item = source.get(root)
    if (item) stack.push({ ...item, parent: undefined })
  } else pushChildren()

  while (stack.length) {
    const item = stack.pop()!
    if (seen.has(item.id)) continue
    seen.add(item.id)
    items.push(item)
    if (item.synthetic?.kind === 'page') continue
    if (item.synthetic?.kind === 'group') {
      if (item.synthetic.expanded && 'group' in item) {
        const group = item.group as Group
        applyPage(group.id, group.id, group.members, id => {
          const child = source.get(id)
          return child && { ...child, parent: group.id }
        }, id => id)
      }
    } else if (item.id === root || expanded(item.id) || state.opened.has(item.id) || included.has(item.id)) pushChildren(item.id)
  }

  return { items, pageActions }
}
