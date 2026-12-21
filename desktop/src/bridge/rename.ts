import { invoke } from '@tauri-apps/api/core'

type Change = { version:1, from:string[], to:string[], undoOf:string|null }
export type RenamePlan = Change & {
  token:string,
  caseOnly:boolean,
  recordId:string,
  executionSupported:boolean,
  requiresRiskAck?:boolean,
  preSnapshotRequired?:boolean,
  impact:{versionGroups:number,finalGroups:number}|null,
}
export type RenameOperation = Change & {
  id:string,
  state:'completed'|'pending'|'conflict'|'intermediate',
  canUndo:boolean,
  intermediate:string|null,
  preSnapshotId?:string|null,
}
export type RenameHistory = {version:1,canRename:boolean,operations:RenameOperation[]}

export function renameSession(session:string,cursor:string) {
  async function run<T extends {version:1}>(command:string,args:Record<string,unknown>={}) {
    const result=await invoke<T>(command,{version:1,session,cursor,...args})
    if(result?.version!==1)throw {code:'UNSUPPORTED_VERSION'}
    return result
  }
  return {
    history:()=>run<RenameHistory>('rename_history'),
    preview:(recordId:string,newName:string)=>run<RenamePlan>('rename_preview',{recordId,newName}),
    undo:(operationId:string)=>run<RenamePlan>('rename_undo_preview',{operationId}),
    execute:(token:string,acknowledgeRisk=false)=>run<RenameOperation>('rename_execute',{token,confirmed:true,acknowledgeRisk}),
  }
}
