import { invoke } from '@tauri-apps/api/core'

type Storage = 'project' | 'private'
export type ProjectView = {
  storage: Storage
  canSave: boolean
  project: null | { id: string; formatVersion: number; topic: string }
}

function projectView(view: ProjectView | null): ProjectView {
  if (!view || (view.storage !== 'project' && view.storage !== 'private') || typeof view.canSave !== 'boolean') {
    throw { code: 'INVALID_PROJECT' }
  }
  if (view.project === null) return view
  if (view.project && Number.isInteger(view.project.formatVersion) && view.project.formatVersion > 1) {
    throw { code: 'NEWER_FORMAT' }
  }
  if (view.project?.formatVersion !== 1 || typeof view.project.id !== 'string' || !view.project.id ||
    typeof view.project.topic !== 'string' || !view.project.topic) {
    throw { code: 'INVALID_PROJECT' }
  }
  return view
}

export async function getProject(session: string, cursor: string) {
  return projectView(await invoke<ProjectView>('project_current', { session, cursor }))
}

export async function saveProject(session: string, cursor: string, topic: string, storage: Storage, privateOnly: boolean, generation?: string) {
  const args = { session, cursor, topic, storage, ...(generation ? { generation } : {}) }
  const view = projectView(await invoke<ProjectView>('project_save', privateOnly ? { ...args, privateOnly } : args))
  if (view.storage !== (privateOnly ? 'private' : storage)) throw { code: 'STORAGE_CHANGED' }
  if (!view.project || view.project.topic !== topic) throw { code: 'INVALID_PROJECT' }
  return view
}
