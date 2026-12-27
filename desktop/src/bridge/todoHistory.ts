import { invoke } from '@tauri-apps/api/core'
import { HUB_PROTOCOL_VERSION as version } from './hub'

type Query = { spaceId:string; expectedRevision:number; todoId:string }
export type TodoEvent = {
  revision:number; at:number; reason:string; subtaskChanges:{id:string; action:string}[]
}

export async function readTodoHistory(session:string, query:Query) {
  const reply = await invoke<Omit<Query,'expectedRevision'> & {revision:number; history:TodoEvent[]}>(
    'hub_todo_detail', {version,session,query})
  if (reply?.spaceId !== query.spaceId) throw {code:'STALE_SESSION'}
  if (reply.todoId !== query.todoId || reply.revision !== query.expectedRevision) throw {code:'STALE_REVISION'}
  if (!Array.isArray(reply.history) || !reply.history.every(event => event && Number.isSafeInteger(event.revision) &&
    event.revision>=0 && event.revision<=query.expectedRevision && Number.isSafeInteger(event.at) && event.at>=0 &&
    typeof event.reason==='string' && Array.isArray(event.subtaskChanges) && event.subtaskChanges.every(change=>
      change && typeof change.id==='string' && change.id && typeof change.action==='string'))) throw {code:'UNSUPPORTED_VERSION'}
  return reply.history
}
