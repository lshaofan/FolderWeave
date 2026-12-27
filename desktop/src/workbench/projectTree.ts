import type { HubProject } from '../bridge/hub'

// 先完成筛选与排序。命中子项而父项不在结果内时，子项是本次视图的根。
export function projectCards(projects: HubProject[], expanded: Set<string>) {
  const byId = new Map(projects.map((p) => [p.id, p]))
  const children = new Map<string, HubProject[]>()
  const roots: HubProject[] = []
  for (const project of projects) {
    if (!project.parentId || !byId.has(project.parentId)) {
      roots.push(project)
      continue
    }
    const list = children.get(project.parentId) ?? []
    list.push(project)
    children.set(project.parentId, list)
  }
  const result: { project: HubProject; parent?: HubProject; color: string; count: number }[] = []
  const pending = roots.reverse().map((project) => ({ project, color: project.color ?? 'var(--accent)' }))
  const seen = new Set<string>()
  while (pending.length) {
    const { project, color } = pending.pop()!
    if (seen.has(project.id)) continue
    seen.add(project.id)
    const items = children.get(project.id) ?? []
    result.push({ project, color, parent: byId.get(project.parentId ?? ''), count: items.length })
    if (expanded.has(project.id))
      for (let i = items.length - 1; i >= 0; i--) pending.push({ project: items[i]!, color })
  }
  return result
}

export function ancestors(project: HubProject, projects: HubProject[]) {
  const byId = new Map(projects.map((p) => [p.id, p]))
  const list: HubProject[] = []
  const seen = new Set<string>()
  let current: HubProject | undefined = project
  while (current && !seen.has(current.id)) {
    list.push(current)
    seen.add(current.id)
    current = byId.get(current.parentId ?? '')
  }
  return list.reverse()
}
