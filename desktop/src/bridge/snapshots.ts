import { invoke } from '@tauri-apps/api/core'

export type SnapshotTrigger = 'manual'

export type SnapshotEntry = {
  id: string
  recordId: string
  path: string[]
  currentPath: string[] | null
  available: boolean
  sha256: string
  size: number
  capturedAtMs: number
  trigger: SnapshotTrigger
  protected: boolean
  note?: string | null
}

export type SnapshotFileOption = {
  id: string
  path: string[]
  available: boolean
  size: number | null
  snapshotCount: number
}

export type SnapshotsSummary = {
  totalSnapshots: number
  protectedSnapshots: number
  uniqueBlobs: number
  logicalBytes: number
  dedupBytes: number
  savedBytes: number
  autoEnabled: boolean
}

export type SnapshotsView = {
  version: 1
  revision: string
  canCapture: boolean
  summary: SnapshotsSummary
  files: SnapshotFileOption[]
  snapshots: SnapshotEntry[]
}

export type SnapshotCaptureRequest = {
  operationId: string
  revision: string
  recordId: string
  note?: string | null
}

export type SnapshotCaptureResult = {
  version: 1
  snapshot: SnapshotEntry
  reusedBlob: boolean
  replayed: boolean
  summary: SnapshotsSummary
}

export type SnapshotVerifyResult = {
  version: 1
  snapshotId: string
  sha256: string
  size: number
  verified: boolean
}

const version = 1
const controlChars = /\p{Cc}/u

export async function readSnapshots(session: string, cursor: string): Promise<SnapshotsView> {
  const view = await invoke<SnapshotsView>('snapshots_read', { version, session, cursor })
  if (view?.version !== version) throw { code: 'UNSUPPORTED_VERSION' }
  return view
}

export async function captureSnapshot(
  session: string,
  cursor: string,
  request: SnapshotCaptureRequest,
): Promise<SnapshotCaptureResult> {
  if (typeof request.note === 'string' && controlChars.test(request.note)) {
    throw { code: 'INVALID_NOTE' }
  }
  const trimmedNote = typeof request.note === 'string' ? request.note.trim() : ''
  const payload = {
    version,
    operationId: request.operationId,
    revision: request.revision,
    recordId: request.recordId,
    ...(trimmedNote ? { note: trimmedNote } : {}),
  }
  const result = await invoke<SnapshotCaptureResult>('snapshots_capture', {
    session,
    cursor,
    request: payload,
  })
  if (result?.version !== version) throw { code: 'UNSUPPORTED_VERSION' }
  return result
}

export async function verifySnapshot(
  session: string,
  cursor: string,
  snapshotId: string,
): Promise<SnapshotVerifyResult> {
  const result = await invoke<SnapshotVerifyResult>('snapshots_verify', {
    version,
    session,
    cursor,
    snapshotId,
  })
  if (result?.version !== version) throw { code: 'UNSUPPORTED_VERSION' }
  return result
}
