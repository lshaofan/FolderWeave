import { invoke } from '@tauri-apps/api/core'

export type PreviewMode = 'side' | 'fullscreen' | 'window' | 'split'

export type FormatOpenBehavior =
  | { kind: 'builtin' }
  | { kind: 'systemDefault' }
  | { kind: 'localApp'; appPath: string }
  | { kind: 'askEachTime' }

export type PreviewPrefs = {
  version: 1
  defaultMode: PreviewMode
  formatBehaviors: Record<string, FormatOpenBehavior>
}

export type PreviewPrefsInput = Omit<PreviewPrefs, 'version'>

export type PreviewComponent = {
  id: string
  name: string
  componentVersion: string
  protocolVersion: number
  platform: string
  license: string
  formats: string[]
  actions: string[]
  verified: boolean
}

export type PreviewComponentList = {
  version: 1
  platform: string
  protocolVersion: number
  components: PreviewComponent[]
}

export type PreviewCacheStatus = {
  version: 1
  budgetBytes: number
  usedBytes: number
  entryCount: number
  activeTasks: number
  maxPrefetch: number
}

export type CopyTargetKind = 'fileName' | 'relativePath' | 'fullPath'

export type CopyTargetResult = {
  version: 1
  kind: CopyTargetKind
  value: string
  copied?: boolean
}

const version = 1

function assertVersion<T extends { version?: unknown }>(reply: T | null | undefined): T {
  if (reply?.version !== version) throw { code: 'UNSUPPORTED_VERSION' }
  return reply
}

export async function readPreviewPrefs(session: string): Promise<PreviewPrefs> {
  const reply = await invoke<PreviewPrefs>('preview_prefs_read', { version, session })
  return assertVersion(reply)
}

export async function savePreviewPrefs(
  session: string,
  prefs: PreviewPrefsInput,
): Promise<PreviewPrefs> {
  const reply = await invoke<PreviewPrefs>('preview_prefs_save', {
    session,
    prefs: { version, defaultMode: prefs.defaultMode, formatBehaviors: prefs.formatBehaviors },
  })
  return assertVersion(reply)
}

export async function listPreviewComponents(session: string): Promise<PreviewComponentList> {
  const reply = await invoke<PreviewComponentList>('preview_components_list', { version, session })
  return assertVersion(reply)
}

export async function readPreviewCacheStatus(session: string): Promise<PreviewCacheStatus> {
  const reply = await invoke<PreviewCacheStatus>('preview_cache_status', { version, session })
  return assertVersion(reply)
}

export async function clearPreviewCache(session: string): Promise<PreviewCacheStatus> {
  const reply = await invoke<PreviewCacheStatus>('preview_cache_clear', { version, session })
  return assertVersion(reply)
}

export async function formatCopyTarget(
  session: string,
  cursor: string,
  recordId: string,
  kind: CopyTargetKind,
): Promise<CopyTargetResult> {
  const reply = await invoke<CopyTargetResult>('preview_copy_target', {
    version,
    session,
    cursor,
    recordId,
    kind,
  })
  const copy = assertVersion(reply)
  if (copy.kind !== kind || typeof copy.value !== 'string' ||
      (kind === 'fullPath' && (copy.copied !== true || copy.value !== ''))) {
    throw { code: 'UNSUPPORTED_VERSION' }
  }
  return copy
}
