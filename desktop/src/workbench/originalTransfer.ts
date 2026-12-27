import { hubTargetResolve, type HubResolvedTarget } from '../bridge/hub'
import { hubTransferPreview, validOriginalName, type OriginalOperation, type TransferHistory, type TransferRoute } from '../bridge/hubTransfer'

export type OriginalForm = {
  type: 'original'; action: OriginalOperation | 'restore'; route?: TransferRoute; batch?: TransferHistory
  parentUnavailable?: boolean; resumeTarget?: TransferRoute
  catalogRevision?: string; name: string; days: string; location: 'default' | 'root' | 'other'; path: string
}

export function originalForm(action: OriginalForm['action'], route: TransferRoute, batch?: TransferHistory): OriginalForm {
  return {type:'original', action, route, batch, name:'', days:'30', location:'default', path:''}
}

export function validOriginal(form: OriginalForm) {
  if (!form.route) return false
  if (form.action === 'trash') return /^[0-9]+$/.test(form.days) && +form.days >= 1 && +form.days <= 3650
  if (form.action === 'rename') return validOriginalName(form.name) && form.name !== form.route.relPath.at(-1)
  if (form.parentUnavailable && form.location === 'default') return false
  return (!form.name || validOriginalName(form.name)) &&
    (form.location !== 'other' || form.path.split('/').every(validOriginalName))
}

type Scope = {spaceId:string; expectedRevision:number}
export type Binding = HubResolvedTarget | Promise<HubResolvedTarget | null> | null | undefined
export async function checkSource(session:string, scope:Scope, route:TransferRoute, binding:Binding, active:()=>boolean) {
  const prior = await binding
  if (!active()) return
  if (prior === null) throw {code:'AMBIGUOUS'}
  const {projectId, folderId, relPath} = route
  const proof = await hubTargetResolve(session,{...scope,projectId,folderId,kind:'file',
    selector:prior ? {by:'record',stableId:prior.stableId} : {by:'entry',relPath}})
  if (JSON.stringify(proof.relPath) !== JSON.stringify(relPath) ||
      (prior && (prior.catalogRevision !== proof.catalogRevision || prior.spaceId !== scope.spaceId ||
       prior.folderId !== folderId || prior.projectId !== projectId || prior.kind !== 'file'))) throw {code:'RESCAN_REQUIRED'}
  return proof.catalogRevision
}

export async function previewOriginal(session:string, scope:Scope, form:OriginalForm, active:()=>boolean) {
  const {route,action,catalogRevision,name,batch,location,path} = form
  if (!route || !validOriginal(form)) throw {code:'INVALID_INPUT'}
  if (action === 'restore') {
    const resume = batch?.status === 'pending' && batch.reverse
    if (!batch?.trash || batch.action !== 'trash' || (!resume && batch.status !== 'completed')) throw {code:'INVALID_PREVIEW'}
    const {projectId,folderId} = route
    const relPath = location === 'other' ? path.split('/') : []
    const parent = location === 'default' ? undefined : await hubTargetResolve(session,
      {...scope,projectId,folderId,kind:'folder',selector:{by:'entry',relPath}})
    if (!active()) return
    const preview = await hubTransferPreview(session,{...scope,action:resume?'resume':'undo',batchId:batch.batchId,
      ...(name ? {newName:name} : {}),
      ...(parent ? {destination:{projectId,folderId,relPath,catalogRevision:parent.catalogRevision}} : {})},batch)
    if (form.resumeTarget) {
      // 上次有冲突的目标已可见，重新预演时也核对未改动的那部分路径。
      const previous = form.resumeTarget.relPath
      const expected = [...(parent ? relPath : previous.slice(0,-1)),name || previous.at(-1)!]
      if (JSON.stringify(preview.items[0]!.destination.relPath) !== JSON.stringify(expected)) throw {code:'INVALID_PREVIEW'}
    }
    return preview
  }
  if (!catalogRevision) throw {code:'RESCAN_REQUIRED'}
  const sources = [{...route,catalogRevision}]
  return hubTransferPreview(session, action === 'rename'
    ? {...scope,action,sources,newName:name}
    : {...scope,action,sources,retentionDays:+form.days})
}
