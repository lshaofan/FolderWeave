import { hubTargetResolve, type HubResolvedTarget } from '../../bridge/hub'
import type { DeliveryScope } from '../../bridge/hubDelivery'
import type { ReferenceSource } from '../projectContextMenus'
import type { HubState } from '../../bridge/hub'
import { transferRoots } from '../transferRoots'
import type { Binding } from '../originalTransfer'

export type DeliveryInput = ReferenceSource & { listedId?:string; currentId?:string; binding?:Binding }
export type DeliveryStart = { baseline?:string; inputs:DeliveryInput[]; scope:DeliveryScope; epoch:number }
export async function resolveSelection(session:string, start:DeliveryStart, active:()=>boolean) {
  const items:HubResolvedTarget[]=[]
  const selected = new Set<string>()
  const {scope,inputs} = start
  for (const {folderId,kind,listedId,currentId,relPath,binding} of inputs) {
    const old = await binding
    if (!active()) throw {code:'CANCELLED'}
    if (old===null || (old && (old.spaceId!==scope.spaceId || old.projectId!==scope.projectId ||
      old.folderId!==folderId || old.kind!==kind || old.revision>scope.expectedRevision ||
      JSON.stringify(old.relPath)!==JSON.stringify(relPath) ||
      (listedId && listedId!==old.stableId && currentId!==old.stableId)))) throw {code:'SOURCE_CHANGED'}
    const stableId = old?.stableId ?? listedId
    const result = await hubTargetResolve(session,{...scope,folderId,kind,
      selector:stableId?{by:'record',stableId}:{by:'entry',relPath}})
    if (!active()) throw {code:'CANCELLED'}
    if (JSON.stringify(result.relPath)!==JSON.stringify(relPath) || (old && old.catalogRevision!==result.catalogRevision) ||
      items.some(i=>i.stableId===result.stableId || (i.folderId===folderId && i.catalogRevision!==result.catalogRevision))) {
      throw {code:'SOURCE_CHANGED'}
    }
    items.push(result)
    if (stableId || !relPath.length) selected.add(result.stableId)
  }
  return {items,selected}
}

export function deliveryPath(state:HubState) {
  const roots = transferRoots(state)
  return (route:Pick<HubResolvedTarget,'folderId'|'projectId'|'relPath'>) => {
    const path = roots.path(route)
    return roots.ambiguous(route) ? path : path?.slice(roots.shortId(route.folderId).length+4)
  }
}
