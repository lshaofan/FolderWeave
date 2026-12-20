import { invoke } from '@tauri-apps/api/core'

export const statuses = ['notStarted', 'inProgress', 'paused', 'completed', 'cancelled', 'archived'] as const
export type Details = {
  name: string
  kind: string
  number: string
  status: typeof statuses[number]
  stage: string | null
  stages: { name: string; color: string }[]
  fields: { name: string; value: string }[]
}
export type OrganizationView = {
  version: 1
  revision: string
  ownerRevision: string
  primary: string
  canSave: boolean
  storage: 'project' | 'private'
  projectId: string | null
  details: Details
  parentId: string | null
  roots: { id: string; label: string; cursor: string | null }[]
  choices: { cursor: string; label: string; projectId: string | null; parentId: string | null; details: Details | null }[]
}

export type Edit = Pick<OrganizationView, 'version' | 'revision' | 'details' | 'parentId'> & {
  roots: { id: string | null; cursor: string | null }[]
  privateOnly: boolean
}

const token = (s: unknown) => typeof s === 'string' && !!s
const optional = (s: unknown) => s === null || token(s)
function details(d: Details) {
  return d && [d.name, d.kind, d.number].every(v => typeof v === 'string') && statuses.includes(d.status) &&
    Array.isArray(d.stages) && d.stages.length <= 32 && d.stages.every(s => token(s?.name) && /^#[\da-f]{6}$/i.test(s?.color)) &&
    (d.stage === null || d.stages.some(s => s.name === d.stage)) && Array.isArray(d.fields) && d.fields.length <= 64 &&
    d.fields.every(f => token(f?.name) && typeof f.value === 'string')
}
function validate(data: OrganizationView) {
  if (data?.version !== 1 || !token(data.revision) || !token(data.ownerRevision) || !token(data.primary) ||
    typeof data.canSave !== 'boolean' || !['private','project'].includes(data.storage) ||
    !optional(data.projectId) || !optional(data.parentId) || !details(data.details) ||
    !Array.isArray(data.roots) || data.roots.length > 63 ||
    !data.roots.every(r => token(r?.id) && token(r.label) && optional(r.cursor)) ||
    !Array.isArray(data.choices) || data.choices.length > 63 ||
    !data.choices.every(c => token(c?.cursor) && token(c.label) && optional(c.parentId) &&
      (c.projectId === null ? c.details === null : token(c.projectId) && c.details && details(c.details)))) {
    throw { code: 'INVALID_ORGANIZATION' }
  }
  return data
}

export async function getOrganization(session: string, cursor: string) {
  return validate(await invoke<OrganizationView>('organization_current', { session, cursor }))
}

export async function saveOrganization(session: string, cursor: string, edit: Edit, generation?: string) {
  const args = { session, cursor, edit }
  const view = validate(await invoke<OrganizationView>('organization_save', generation ? { ...args, generation } : args))
  if (!view.projectId || view.revision === edit.revision || view.details.name !== edit.details.name) {
    throw { code: 'STORAGE_CHANGED' }
  }
  return view
}
