import { invoke } from '@tauri-apps/api/core'

export type Scope = 'project' | 'space'
export type Entry = {
  id: string
  path: string[]
  kind: 'folder' | 'file'
  state: 'present' | 'review' | 'missing'
  size: number | null
  modifiedMs?: number | null
}
export type Catalog = { revision: string, records: Entry[] }
export const kinds = ['text','multiline','number','money','percent','date','dateRange','singleSelect',
  'multiSelect','boolean','file','project','knowledge','url'] as const
export type Kind = typeof kinds[number]
export type Field = { id: string, name: string, kind: Kind, options: string[] }
export type Tag = { id: string, name: string, icon: string, parentId: string | null, color: string, count: number, affectedProjects:number, affectedRecords:number }
export type Values = Record<string,string[]>
export type Metadata = {
  version: 1, scope: Scope, canSave: boolean, revision: string, projectId: string
  undoBatchPreview?: {recordIds:string[], tagIds:string[], fieldIds:string[]}
  undoMergePreview?: {source:string, into:string, affectedProjects:number, affectedRecords:number}
  canUndoMerge:boolean, canUndoBatch:boolean, tags: Tag[], fields: Field[], templates: {id: string, name: string, fieldIds: string[]}[]
  assignments: { recordId: string, tagIds: string[], values: Values }[]
}
export type Panel = {data: Metadata | null, projects: {id:string,label:string}[]}
export type Action =
  | {op:'createTag', name:string, icon:string, parentId:string|null, color:string}
  | {op:'renameTag', id:string, name:string}
  | {op:'undoMerge'}
  | {op:'undoBatch'}
  | {op:'mergeTag', id:string, into:string}
  | {op:'tag', recordIds:string[], tagIds:string[], remove:boolean}
  | {op:'createField', name:string, kind:Kind, options:string[]}
  | {op:'createTemplate', name:string, fieldIds:string[]}
  | {op:'assign', recordIds:string[], values:Values}

export function readCatalog(session:string,cursor:string,known?:string) {
  return invoke<Catalog|null>('catalog_read',{session,cursor,known})
}

export function watchCatalog(session:string,cursor:string,changed:()=>void) {
  window.addEventListener('folderweave-catalog',changed)
  window.addEventListener('focus',changed)
  return () => {
    window.removeEventListener('folderweave-catalog',changed)
    window.removeEventListener('focus',changed)
    void invoke('catalog_cancel',{session,cursor}).catch(()=>{})
  }
}

export function readMetadata(session:string,cursor:string,scope:Scope) {
  return invoke<Panel>('metadata_current',{session,cursor,scope})
}

export function applyMetadata(session:string,cursor:string,catalogRevision:string,meta:Metadata,action:Action,confirmed:boolean) {
  const {scope,revision,version}=meta
  return invoke<Panel>('metadata_apply',{session,cursor,catalogRevision,edit:{scope,revision,version,action,confirmed}})
}
