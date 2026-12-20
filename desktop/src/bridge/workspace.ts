import { invoke } from '@tauri-apps/api/core'

export type Mode = 'readOnly' | 'organize' | 'manage'
export type Workspace = {
  session: string
  activeId: string
  mode: Mode
  spaces: { id: string; name: string }[]
}

export type SpaceChange = { name: string } | { id: string } | { mode: Mode }

export function getWorkspace() {
  return invoke<Workspace>('workspace_current')
}

export function changeWorkspace(session: string, change: SpaceChange) {
  const command = 'name' in change ? 'workspace_create'
    : 'id' in change ? 'workspace_switch' : 'workspace_mode'
  return invoke<Workspace>(command, { session, ...change })
}
