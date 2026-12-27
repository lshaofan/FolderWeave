import { invoke } from '@tauri-apps/api/core'
import { HUB_PROTOCOL_VERSION as version, validateHubTarget, type HubResolvedTarget } from './hub'

export type CopyTextAction = 'copyName' | 'copyPath' | 'copyRelativePath'
export type ExternalAction = CopyTextAction | 'open' | 'openPreferred' | 'openWith' | 'copyFile' | 'reveal' | 'dragOut' | 'recheck'

function identity({ projectId, folderId, kind, stableId, catalogRevision }: HubResolvedTarget) {
  return { projectId, folderId, kind, stableId, catalogRevision }
}

export async function hubExternalAction(session: string, proof: HubResolvedTarget, action: ExternalAction) {
  const query = { spaceId: proof.spaceId, expectedRevision: proof.revision, ...identity(proof), action, operationId: crypto.randomUUID() }
  const reply = await invoke<HubResolvedTarget>('hub_external_action', { version, session, query })
  const result = validateHubTarget({ ...query, selector: { by: 'record', stableId: proof.stableId } }, reply)
  if (action !== 'recheck' && (result.catalogRevision !== proof.catalogRevision ||
    JSON.stringify(result.relPath) !== JSON.stringify(proof.relPath))) throw { code: 'IDENTITY_CHANGED' }
  return result
}

export function hubExternalCopyText(session: string, proofs: HubResolvedTarget[], action: CopyTextAction) {
  const first = proofs[0]!
  const query = { spaceId: first.spaceId, expectedRevision: first.revision, operationId: crypto.randomUUID(),
    action, items: proofs.map(identity) }
  return invoke<void>('hub_external_copy_text', { version, session, query })
}
