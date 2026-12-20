import { invoke } from '@tauri-apps/api/core'

export const textTypes = ['txt','md','csv','log','json'] as const
export type TextType = typeof textTypes[number]
export type Hit = {
  tabId: string
  recordId: string
  root: string
  path: string[]
  kind: 'file'|'folder'
  source: 'name'|'path'|'basic'|'tag'|'note'|'body'
  excerpt: string
  ranges: [number,number][]
  size: number | null
}
export type SearchView = {
  revision: string
  version: 1
  workspacePaused: boolean
  paused: boolean
  cleared: boolean
  bytes: number
  indexed: number
  total: number
  hits: Hit[]
  scopes: {tabId: string, path: string[], types: TextType[]}[]
}
export type Edit =
  | {action:'text',cursor:string,scope:'root'|'current',types:TextType[]}
  | {action:'workspace',paused:boolean}
  | {action:'pause'|'resume'|'clear'|'rebuild'}

export async function readSearch(session:string, requestId:string, query:string, settingsOnly=false) {
  const response=await invoke<SearchView>('search_read',{version:1,session,requestId,query:settingsOnly?'':query,settingsOnly})
  if(response.version!==1)throw {code:'INCOMPATIBLE_HOST'}
  return response
}
export function cancelSearch(session:string,requestId:string) {
  return invoke<void>('search_cancel',{version:1,session,requestId})
}
export function controlSearch(session:string,revision:string,edit:Edit) {
  return invoke<void>('search_control',{version:1,session,edit:{revision,...edit}})
}
