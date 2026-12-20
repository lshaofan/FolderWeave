import type { DirectorySource } from '../bridge/directoryLinks'
import type { FolderPage } from '../bridge/folder'
import { readCatalog } from '../bridge/catalog'
import { readOverview, updateOverview } from '../bridge/overview'
import { applyInbox, readInbox } from '../bridge/inbox'

export async function openTree(session:string,page:FolderPage,origin:DirectorySource){
  if(page.tabId!==origin.tabId)return false
  const view=await readOverview(session,page.cursor)
  if(view?.version!==1)return false
  const catalog=await readCatalog(session,page.cursor)
  if(!catalog?.records.some(entry=>entry.id===origin.recordId&&entry.state==='present'))return false
  const updated=await updateOverview(session,page.cursor,view.revision,{kind:'select',view:'tree'})
  return updated?.version===1&&!updated.canvasId&&updated.remembered==='tree'
}

export async function collectSource(session:string,source:DirectorySource){
  const inbox=await readInbox(session)
  if(!inbox.canEdit)throw {code:'READ_ONLY'}
  await applyInbox(session,inbox.revision,{op:'source',...source})
}
