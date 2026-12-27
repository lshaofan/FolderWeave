import { invoke } from '@tauri-apps/api/core'
import {
  checkState,
  HUB_PROTOCOL_VERSION as version,
  type HubState,
  type HubResolvedTarget,
  type HubWriteGuard,
} from './hub'
export type Rect = { x: number; y: number; width: number; height: number }
export type CadAnchor = {
  type: 'cadCoordLayer'
  layer: string
  space?: 'model' | 'layout'
  hiddenLayers?: string[]
  x: number
  y: number
  zoom: number
}
export type Anchor =
  | CadAnchor
  | ({ type: 'pdfPageRect'; page: number } & Rect)
  | ({ type: 'imageRect' } & Rect)
  | { type: 'slideIndex'; slide: number }
  | { type: 'codeLineRange'; startLine: number; endLine: number }
  | { type: 'markdownHeading'; heading: string; paragraphIndex: number }
  | { type: 'sheetCellRange'; sheet: string; startCell: string; endCell: string }
  | { type: 'mediaTimeRange'; startMs: number; endMs: number }
export type Capture = { anchor: Anchor; excerpt: string; imageDataUrl?: string; textOffset?: number }
export type Evidence = Capture & { capturedAt: number; capturedVersion: string; sha256: string }
export type EvidenceReply =
  | ({ status: 'current'; target: HubResolvedTarget; sourceVersion: string } & Evidence)
  | ({ status: 'changed' } & Evidence)
  | { status: 'missing' | 'unavailable' }
type Scope = { spaceId: string; projectId: string; expectedRevision: number }
export const validVersion = (v?: string): v is string => !!v && /^[a-f\d]{64}$/i.test(v)
export const validImage = (data?: string): data is string =>
  !!data && /^data:image\/(?:jpeg|png);base64,[a-zA-Z0-9+/]+=*$/.test(data)
export function pinExcerpt(
  session: string,
  proof: HubResolvedTarget,
  sourceVersion: string,
  input: Capture & { cardId: string; x: number; y: number },
  guard: HubWriteGuard,
) {
  const { spaceId, projectId, folderId, kind, stableId, catalogRevision, revision } = proof
  if (
    kind !== 'file' ||
    guard.spaceId !== spaceId ||
    guard.expectedRevision !== revision ||
    !validVersion(sourceVersion)
  )
    throw { code: 'STALE_REVISION' }
  return checkState(
    invoke<HubState>('hub_excerpt_pin', {
      version,
      session,
      input: {
        ...input,
        projectId,
        source: { spaceId, projectId, folderId, kind, stableId, catalogRevision },
        sourceVersion,
      },
      guard,
    }),
    spaceId,
  )
}
export async function readExcerpt(session: string, query: Scope & { cardId: string }): Promise<EvidenceReply> {
  const r = await invoke<EvidenceReply>('hub_excerpt_read', { version, session, query })
  if (r?.status !== 'current' && r?.status !== 'changed')
    return { status: r?.status === 'missing' ? 'missing' : 'unavailable' }
  if (
    !r.anchor ||
    (r.anchor.type === 'cadCoordLayer' &&
      (!r.anchor.layer ||
        typeof r.anchor.layer !== 'string' ||
        !['model', 'layout'].includes(r.anchor.space ?? 'model') ||
        ![r.anchor.x, r.anchor.y, r.anchor.zoom].every(Number.isFinite) ||
        r.anchor.zoom <= 0)) ||
    typeof r.excerpt !== 'string' ||
    (r.textOffset !== undefined &&
      (r.anchor.type !== 'codeLineRange' || !Number.isSafeInteger(r.textOffset) || r.textOffset < 0)) ||
    !validVersion(r.capturedVersion) ||
    !validVersion(r.sha256) ||
    !Number.isFinite(r.capturedAt) ||
    (r.imageDataUrl && !validImage(r.imageDataUrl))
  )
    return { status: 'unavailable' }
  if (r.status === 'current') {
    const t = r.target
    if (
      t?.spaceId !== query.spaceId ||
      t.projectId !== query.projectId ||
      t.revision !== query.expectedRevision ||
      t.kind !== 'file' ||
      !t.folderId ||
      !t.stableId ||
      !t.catalogRevision ||
      !t.relPath?.length ||
      !t.relPath.every((x) => typeof x === 'string' && x && !['.', '..'].includes(x) && !x.includes('/')) ||
      !validVersion(r.sourceVersion)
    )
      return { status: 'unavailable' }
  }
  return r
}
export async function readPdfPage(session: string, proof: HubResolvedTarget, sourceVersion: string, page: number) {
  const { spaceId, revision: expectedRevision, projectId, folderId, stableId, catalogRevision } = proof
  const reply = await invoke<{ page: number; pageCount: number; imageDataUrl: string }>('hub_excerpt_pdf_page', {
    session,
    version,
    query: { spaceId, expectedRevision, projectId, folderId, stableId, catalogRevision, sourceVersion, page },
  })
  if (reply.page !== page || reply.pageCount < page || !validImage(reply.imageDataUrl))
    throw { code: 'PDF_PAGE_UNAVAILABLE' }
  return reply
}

export async function readExcerptImage(session: string, proof: HubResolvedTarget, sourceVersion: string) {
  const { spaceId, revision: expectedRevision, projectId, folderId, stableId, catalogRevision } = proof
  const reply = await invoke<{ imageDataUrl: string }>('hub_excerpt_image', {
    session,
    version,
    query: { spaceId, expectedRevision, projectId, folderId, stableId, catalogRevision, sourceVersion },
  })
  if (!validImage(reply.imageDataUrl)) throw { code: 'IMAGE_UNAVAILABLE' }
  return reply.imageDataUrl
}
