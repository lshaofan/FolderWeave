import type { HubState } from '../../bridge/hub'
import { versionLabels } from '../versions/useVisibleVersions'

export const placePrefix = '地点：'
export function isPlaceTag(tag: string) {
  return tag.startsWith(placePrefix) && !!tag.slice(placePrefix.length).trim()
}
export function placeLabels(tags: string[]) {
  return tags
    .filter(isPlaceTag)
    .map((tag) => tag.slice(placePrefix.length).trim())
}

export interface Place {
  label: string
  city?: string
  district?: string
}
export function parsePlace(value: string): Place {
  const label = value.trim()
  // 只识别用户明确分隔的层级。旧项目地点原样保留，不从单位、地址或项目名推测。
  const parts = label.split('/').map((s) => s.trim())
  if (parts.some((p) => !p)) return { label }
  const first = parts[0]!
  const municipality = /^(?:北京|上海|天津|重庆)市?$/.test(first)
  if (municipality && parts.length <= 2) return { label, city: first, ...(parts[1] && { district: parts[1] }) }
  const administrative = /(省|自治区|特别行政区)$/.test(first) && /(市|州|地区|盟)$/.test(parts[1] ?? '')
  if (parts.length === 2 && administrative) return { label, city: parts.join(' / ') }
  if (parts.length === 3 && (administrative || label.split(/\s+\/\s+/).length === 3)) {
    return { label, city: first + ' / ' + parts[1], district: parts[2] }
  }
  return { label }
}

export type Filters = { city: string; district: string; role: string; stage: string; query: string }
export const emptyFilters: Filters = { city: '', district: '', role: '', stage: '', query: '' }
type Link = { contactId: string; projectId: string; roleKey: string; stage: string }
type RoleKind = HubState['contactAssignments'][number]['kind'] | 'linkedReview' | 'owner'
const assignmentNames = {
  project: ['项目指派', 'Project assignment'],
  file: ['文件指派', 'File assignment'],
  review: ['本地评审计划', 'Local review plan'],
  linkedReview: ['已有评审关联', 'Linked review'],
  mention: ['@ 提及', 'Mention'],
} as const

function stageOptions(state: HubState, zh: boolean) {
  const known = new Set(state.prefs.stages.map((stage) => stage.id))
  // 原阶段 ID 即使互不相同也只对应一个筛选项，且不会与后来新增的真实阶段共用键。
  const key = (id: string) => (known.has(id) ? 'stage:' + id : 'missing')
  const options = state.prefs.stages.map((stage) => ({
    id: key(stage.id),
    name: stage.name === (zh ? '全部' : 'All') ? (zh ? '全部（阶段）' : 'All (stage)') : stage.name,
  }))
  if (state.projects.some((project) => !known.has(project.stageId))) {
    const name = zh ? '未归类阶段' : 'Unclassified'
    const duplicate = options.some((stage) => stage.name === name)
    options.push({
      id: 'missing',
      name: duplicate ? (zh ? '未归类阶段（原阶段不可用）' : 'Unclassified (stage unavailable)') : name,
    })
  }
  return { key, labels: versionLabels(options) }
}

type Entry = {
  kind: 'project' | 'contact'
  id: string
  name: string
  places: Place[]
  links: Link[]
  stage?: string
  extra: string
}
const sort = (rows: string[]) => [...new Set(rows)].sort((a, b) => a.localeCompare(b))
export function placeIndex(state: HubState, zh: boolean) {
  const projectNames = versionLabels(state.projects)
  const contactNames = versionLabels(
    state.contacts.map((c) => ({ id: c.id, name: [c.name, c.org].filter(Boolean).join(' · ') })),
  )
  const { key: stageKey, labels: stages } = stageOptions(state, zh)
  const projects = new Map<string, Entry>()
  const contacts = new Map<string, Entry>()
  for (const p of state.projects) {
    projects.set(p.id, {
      kind: 'project',
      id: p.id,
      name: projectNames.get(p.id)!,
      places: p.location?.trim() ? [parsePlace(p.location)] : [],
      links: [],
      stage: stageKey(p.stageId),
      extra: [p.code, p.department].filter(Boolean).join(' · '),
    })
  }
  for (const c of state.contacts)
    contacts.set(c.id, {
      kind: 'contact',
      id: c.id,
      name: contactNames.get(c.id)!,
      places: placeLabels(c.tags).map(parsePlace),
      links: [],
      extra: c.title ?? '',
    })
  const seen = new Set<string>()
  const roles = new Map<string, string>()
  const add = (projectId: string, contactId: string, kind: RoleKind, role = '') => {
    const project = projects.get(projectId),
      contact = contacts.get(contactId)
    const roleKey = JSON.stringify([kind, role])
    const key = JSON.stringify([projectId, contactId, roleKey])
    if (!project || !contact || (kind !== 'owner' && !role) || seen.has(key)) return
    seen.add(key)
    roles.set(
      roleKey,
      kind === 'owner'
        ? zh
          ? '项目负责人'
          : 'Project owner'
        : [assignmentNames[kind][zh ? 0 : 1], role].join(' · '),
    )
    const edge = { projectId, contactId, roleKey, stage: project.stage! }
    project.links.push(edge)
    contact.links.push(edge)
  }
  for (const a of state.contactAssignments) {
    const kind = a.kind === 'review' && a.reviewId ? 'linkedReview' : a.kind
    add(a.projectId, a.contactId, kind, a.role)
  }
  for (const p of state.projects) if (p.ownerContactId) add(p.id, p.ownerContactId, 'owner')
  const rows = [...projects.values(), ...contacts.values()]
  const places = rows.flatMap((r) => r.places)
  return {
    projectNames,
    contactNames,
    stages,
    rows,
    places,
    cities: sort(places.flatMap((p) => (p.city ? [p.city] : []))),
    districts: (city: string) =>
      sort(places.flatMap((p) => (p.district && (!city || p.city === city) ? [p.district] : []))),
    roles: new Map([...roles].sort((a, b) => a[1].localeCompare(b[1]))),
  }
}

export function filterPlaces(rows: Entry[], filter: Filters) {
  const query = filter.query.trim().toLowerCase()
  return rows.flatMap((row) => {
    const links = row.links.filter(
      (l) => (!filter.role || l.roleKey === filter.role) && (!filter.stage || l.stage === filter.stage),
    )
    if (row.kind === 'project' && filter.stage && row.stage !== filter.stage) return []
    if ((filter.role || (row.kind === 'contact' && filter.stage)) && !links.length) return []
    const places = row.places.filter(
      (p) => (!filter.city || p.city === filter.city) && (!filter.district || p.district === filter.district),
    )
    if ((filter.city || filter.district) && !places.length) return []
    if (query && ![row.name, row.extra, ...places.map((p) => p.label)].some((s) => s.toLowerCase().includes(query)))
      return []
    return [{ ...row, links, places }]
  })
}
