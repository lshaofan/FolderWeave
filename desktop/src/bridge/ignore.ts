import { invoke } from '@tauri-apps/api/core'
import type { FolderPage } from './folder'

export type Rule = { kind: 'name' | 'extension' | 'directory'; value: string }
export type Scope = 'global' | 'project'
export type IgnoreView = {
  version: 1
  revision: string
  global: Rule[]
  project: Rule[]
  followGit: boolean
  globalWritable: boolean
  projectState: 'project' | 'private' | 'missing' | 'blocked' | 'readOnly'
}

function validList(value: Rule[]) {
  return Array.isArray(value) && value.length <= 128 && value.every(rule =>
    rule && ['name', 'extension', 'directory'].includes(rule.kind) && typeof rule.value === 'string')
}

export async function getRules(session: string, cursor: string) {
  const data = await invoke<IgnoreView>('ignore_current', { session, cursor })
  if (data?.version !== 1 || typeof data.revision !== 'string' || !data.revision ||
    typeof data.globalWritable !== 'boolean' || typeof data.followGit !== 'boolean' ||
    !['project', 'private', 'missing', 'blocked', 'readOnly'].includes(data.projectState) ||
    !validList(data.global) || !validList(data.project)) {
    throw { code: 'INVALID_RULES' }
  }
  return data
}

export function saveRules(session: string, cursor: string, edit: {
  version: 1; revision: string; rules: Rule[]; scope: Scope; followGit: boolean; allowFile: boolean
}) {
  return invoke<FolderPage>('ignore_save', { session, cursor, edit })
}
