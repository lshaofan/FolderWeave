import { invoke } from '@tauri-apps/api/core'
import { useObservedHits, type GraphHit } from './graphSearch'

import type { GraphSource } from './graph'

export type DirectorySource = GraphSource
type Origin = DirectorySource & {revision:string; kind:'backlinks'|'attachments'}

export function useDirectoryLinks(session:string,origin:Origin|undefined,onExpired:()=>void) {
  return useObservedHits(session,JSON.stringify(origin),onExpired,async subscriptionId=>{
    const page=await invoke<{version:1;hits:GraphHit[];truncated:boolean}>('directory_links',
      {version:1,session,...origin,subscriptionId})
    if(page?.version!==1||!Array.isArray(page.hits))throw {code:'UNSUPPORTED_VERSION'}
    return page
  })
}
