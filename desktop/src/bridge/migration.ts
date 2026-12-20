import { invoke } from '@tauri-apps/api/core'
import type { ProjectView } from './project'

export type MigrationPreview = NonNullable<ProjectView['project']> & {
  token: string
  source: ProjectView['storage']
  target: ProjectView['storage']
  requiredBytes: number
  availableBytes: number
  git: boolean
  recovery: boolean
}

function size(value: number) {
  return Number.isSafeInteger(value) && value >= 0
}

export async function previewMigration(session: string, cursor: string) {
  const plan = await invoke<MigrationPreview>('migration_preview', { session, cursor })
  if (plan?.formatVersion > 1) throw { code: 'NEWER_FORMAT' }
  if (!plan || plan.formatVersion !== 1 || typeof plan.token !== 'string' || !/^[0-9a-f]{64}$/.test(plan.token) ||
    typeof plan.id !== 'string' || !plan.id || typeof plan.topic !== 'string' || !plan.topic ||
    (plan.source !== 'project' && plan.source !== 'private') || (plan.target !== 'project' && plan.target !== 'private') ||
    typeof plan.git !== 'boolean' || typeof plan.recovery !== 'boolean' || (!plan.recovery && plan.source === plan.target) ||
    !size(plan.requiredBytes) || !size(plan.availableBytes)) throw { code: 'INVALID_PROJECT' }
  return plan
}

export async function applyMigration(session: string, cursor: string, plan: MigrationPreview) {
  const view = await invoke<ProjectView>('migration_apply', { session, cursor, token: plan.token })
  if (view?.storage !== plan.target || view.canSave !== false || view.project?.id !== plan.id ||
    view.project.formatVersion !== plan.formatVersion || view.project.topic !== plan.topic) throw { code: 'STORAGE_CHANGED' }
}
