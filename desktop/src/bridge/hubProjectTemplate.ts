import { invoke } from '@tauri-apps/api/core'
import { checkState, HUB_PROTOCOL_VERSION as version, type HubState, type HubWriteGuard } from './hub'

type Scope = Omit<HubWriteGuard, 'operationId'>
export type TemplateSource =
  | { kind: 'project'; projectId: string; name: string }
  | { kind: 'package'; text: string }

export type TemplateSlot = { id: string; label: string }
export type ProjectTemplatePlan = {
  directories: string[]
  stages: string[]
  reviews: string[]
  rules: string[]
  roles: string[]
  references: string[]
  fields: string[]
}
type TemplateTask = {
  id: string
  title: string
  dependencies: string[]
  milestone: boolean
  roleId: string | null
}
export type TemplateSummary = Omit<ProjectTemplatePlan, 'roles' | 'references'> & {
  templateId: string
  name: string
  version: number
  projectType: string
  ownerRole: string | null
  additionalTexts: string[]
  roles: TemplateSlot[]
  references: TemplateSlot[]
  canvasTitles: string[]
  tasks: (TemplateTask & {
    kind: string
    priority: string
    weight: number
    startOffset: number | null
    dueOffset: number | null
    subtasks: string[]
  })[]
  warnings: string[]
}
export type TemplatePreview = {
  previewId: string
  startDate: string
  dueDate: string | null
  tasks: (TemplateTask & { startDate: string | null; dueDate: string | null })[]
  conflicts: string[]
  warnings: string[]
}

export async function prepareProjectTemplate(session: string, scope: Scope, source: TemplateSource) {
  const summary = await invoke<TemplateSummary>('hub_project_template_prepare', { version, session, query: { ...scope, source } })
  if (!summary?.templateId || typeof summary.projectType !== 'string' || !summary.projectType.trim() ||
      !Array.isArray(summary.roles) ||
      (summary.ownerRole !== null && !summary.roles.some(role => role.id === summary.ownerRole)) ||
      !Array.isArray(summary.additionalTexts) || summary.additionalTexts.some(text => typeof text !== 'string') ||
      !Array.isArray(summary.tasks) || summary.tasks.some(task =>
        !Array.isArray(task.subtasks) || task.subtasks.some(text => typeof text !== 'string')))
    throw { code: 'IDENTITY_CHANGED' }
  return summary
}

export async function previewProjectTemplate(session: string, query: Scope & {
  templateId: string
  name: string
  code: string
  startDate: string
  roleMappings: Record<string, string>
  referenceMappings: Record<string, string>
}) {
  const next = await invoke<TemplatePreview>('hub_project_template_preview', { version, session, query })
  if (!next?.previewId || next.startDate !== query.startDate || !Array.isArray(next.conflicts))
    throw { code: 'IDENTITY_CHANGED' }
  return next
}

export async function exportProjectTemplate(session: string, templateId: string, guard: HubWriteGuard) {
  const reply = await invoke<{ saved: true; fileName: string }>('hub_project_template_export',
    { version, session, input: { templateId }, guard })
  if (reply?.saved !== true || typeof reply.fileName !== 'string' || !/^[^/\\]+\.fwtemplate$/i.test(reply.fileName))
    throw { code: 'IDENTITY_CHANGED' }
  return reply.fileName
}

export async function applyProjectTemplate(session: string, previewId: string, guard: HubWriteGuard) {
  const next = await checkState(invoke<HubState>('hub_project_template_apply',
    { version, session, input: { previewId }, guard }), guard.spaceId)
  if (!next.relatedProjectId || !next.projects.some(project => project.id === next.relatedProjectId))
    throw { code: 'IDENTITY_CHANGED' }
  return next
}
