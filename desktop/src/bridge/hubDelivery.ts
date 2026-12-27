import { invoke } from '@tauri-apps/api/core'
import { checkState, HUB_PROTOCOL_VERSION as version, hubTargetResolve, validateHubTarget,
  type HubResolvedTarget, type HubState, type HubWriteGuard } from './hub'

export type DeliveryScope = { spaceId:string; projectId:string; expectedRevision:number }
type Options = { recipient:string; purpose:string; notes:string; outputName:string; mode:'zip'|'folder' }
type Endpoint = Omit<HubResolvedTarget,'relPath'|'revision'>
export type DeliveryQuery = Options & DeliveryScope & {
  baseline?:string; selection:Endpoint[]; destination:Endpoint; exclude:string[]
}
export type Summary = Options & { deliveryId:string; projectId:string; count:number; createdAt:number }
type Detail = {stableId:string; folderId:string; groupId:string|null; finalId:string|null}
export type Planned = Detail & { relPath:string[]|null; outputName:string|null; size:number|null; sha256:string|null; blockedReason:string|null }
export type Preview = Pick<Options,'mode'|'outputName'> & {previewId:string; canApply:boolean; risks:string[]; items:Planned[]}
type Compared = Detail & {outputName:string; size:number; sha256:string; status:'unchanged'|'changed'|'unavailable'
  finalChanged:boolean|null; target:HubResolvedTarget|null}
export type Report = {record:Summary; packageStatus:'verified'|'changed'|'unavailable'; items:Compared[]}

function invalid():never { throw {code:'INVALID_PREVIEW'} }
const text = (v:unknown):v is string => typeof v === 'string' && !!v
const segment = (v:unknown) => text(v) && !/[\\/\0]/.test(v) && v!=='.' && v!=='..'
const file = (v:Planned|Compared) => segment(v.outputName) && Number.isSafeInteger(v.size) && v.size!>=0 &&
  typeof v.sha256==='string' && /^[a-f0-9]{64}$/.test(v.sha256)
const detail = (v:Detail) => v && text(v.folderId) && text(v.stableId) &&
  (v.groupId===null || text(v.groupId)) && (v.finalId===null || (text(v.finalId) && text(v.groupId)))
const summary = (v:Summary, q:DeliveryScope) => v && v.projectId===q.projectId && text(v.deliveryId) &&
  Number.isSafeInteger(v.count) && v.count>0 && v.count<=100 && ['zip','folder'].includes(v.mode) &&
  Number.isSafeInteger(v.createdAt) && segment(v.outputName) && text(v.recipient) && text(v.purpose) && typeof v.notes==='string'
export function endpoint({spaceId,projectId,folderId,stableId,kind,catalogRevision}:HubResolvedTarget):Endpoint {
  return {spaceId,projectId,folderId,stableId,kind,catalogRevision}
}
export async function resolveDestination(session:string, scope:DeliveryScope, folderId:string, path:string) {
  const relPath = path ? path.split('/') : []
  if (!relPath.every(segment)) throw {code:'INVALID_INPUT'}
  return hubTargetResolve(session,{...scope,folderId,kind:'folder',selector:{by:'entry',relPath}})
}

export async function previewDelivery(session:string, query:DeliveryQuery, sources:HubResolvedTarget[]) {
  const plan = await invoke<Preview>('hub_delivery_preview',{version,session,query})
  const expected = query.outputName + (query.mode==='zip' && !/\.zip$/i.test(query.outputName)?'.zip':'')
  if (!plan || !text(plan.previewId) || plan.outputName!==expected || plan.mode!==query.mode ||
    !Array.isArray(plan.risks) || !plan.risks.every(text) || !Array.isArray(plan.items) || plan.items.length>100 ||
    !plan.items.every(row=>detail(row) && !query.exclude.includes(row.stableId) &&
      (row.blockedReason===null ? file(row) && !!row.relPath && (!row.groupId || !!row.finalId) : text(row.blockedReason)) &&
      (row.relPath===null || (Array.isArray(row.relPath) && row.relPath.length>0 && row.relPath.every(segment))) &&
      (!['RESTRICTED','UNVERIFIED'].includes(row.blockedReason ?? '') ||
        (row.relPath===null && row.outputName===null && row.sha256===null && row.size===null)) &&
      sources.some(s=>row.folderId===s.folderId && (s.kind==='file'
        ? row.stableId===s.stableId && (!row.relPath || JSON.stringify(row.relPath)===JSON.stringify(s.relPath))
        : !row.relPath || (s.relPath.length<row.relPath.length && s.relPath.every((p,i)=>p===row.relPath![i]))))) ||
    sources.some(s=>s.kind==='file' && !query.exclude.includes(s.stableId) && !plan.items.some(i=>i.stableId===s.stableId)) ||
    new Set(plan.items.map(r=>r.stableId)).size!==plan.items.length ||
    plan.canApply!==(!!plan.items.length && plan.items.every(i=>!i.blockedReason))) invalid()
  return plan
}
export async function applyDelivery(session:string, previewId:string, riskAcknowledged:boolean, guard:HubWriteGuard) {
  const state = await checkState(invoke<HubState>('hub_delivery_apply',{version,session,previewId,confirmed:true,riskAcknowledged,guard}),guard.spaceId)
  if (state.revision<=guard.expectedRevision) invalid()
  return state
}
export async function deliveryHistory(session:string, query:DeliveryScope) {
  const rows = await invoke<Summary[]>('hub_delivery_history',{version,session,query})
  if (!Array.isArray(rows) || !rows.every(r=>summary(r,query)) || new Set(rows.map(r=>r.deliveryId)).size!==rows.length) invalid()
  return rows
}
export async function checkDelivery(session:string, query:DeliveryScope & {deliveryId:string}) {
  const report = await invoke<Report>('hub_delivery_check',{version,session,query})
  if (!report || !summary(report.record,query) || report.record.deliveryId!==query.deliveryId ||
    !['verified','changed','unavailable'].includes(report.packageStatus) || !Array.isArray(report.items) ||
    report.items.length!==report.record.count || !report.items.every(row=>detail(row) && file(row) &&
      ['unchanged','changed','unavailable'].includes(row.status) && (row.status==='unavailable' || !!row.target) &&
      (typeof row.finalChanged==='boolean' || row.finalChanged===null)) ||
    new Set(report.items.map(r=>r.stableId)).size!==report.items.length) invalid()
  for (const row of report.items) {
    if (row.target) validateHubTarget({...query,folderId:row.folderId,kind:'file',selector:{by:'record',stableId:row.stableId}},row.target)
  }
  return report
}

export type Difference = { folderId:string; stableId:string; name:string; change:'added'|'removed'|'content'|'metadata'|'same' }
export async function compareDeliveries(session:string, query:DeliveryScope & {beforeId:string;afterId:string}) {
  const rows=await invoke<Difference[]>('hub_delivery_compare',{version,session,query})
  if (!Array.isArray(rows) || rows.length>200 || !rows.every(row=>row && text(row.folderId) && text(row.stableId)
    && text(row.name) && ['added','removed','content','metadata','same'].includes(row.change))) invalid()
  return rows
}
